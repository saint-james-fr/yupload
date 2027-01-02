use anyhow::{Context, Result};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Writes a file only its owner can read (on Windows, the user's folder does that). With
/// `replace`, an existing file is swapped in one step, never left half written.
pub fn write_private(path: &Path, content: &[u8], replace: bool) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let target = if replace { path.with_extension("tmp") } else { path.to_path_buf() };
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if replace {
        // Left by a run that stopped in the middle.
        let _ = std::fs::remove_file(&target);
    }
    options.open(&target)?.write_all(content)?;
    if replace {
        std::fs::rename(&target, path)?;
    }
    Ok(())
}

/// Where the desktop app keeps the user's data, for a program that has no Tauri to ask.
pub fn default_data_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA")?
    } else {
        var("XDG_DATA_HOME").filter(|dir| dir.is_absolute()).or_else(|| Some(var("HOME")?.join(".local/share")))?
    };
    Some(base.join("com.maxencerobinet.yupload"))
}

/// Maximum file sizes
pub const MAX_AUDIO_SIZE_BYTES: u64 = 524_288_000; // 500MB
pub const MAX_IMAGE_SIZE_BYTES: u64 = 20_971_520; // 20MB

/// Folders of a run that crashed are removed by the next start after this long.
const STALE_TEMP_AGE: Duration = Duration::from_secs(24 * 3600);

/// One per user: on a shared Linux machine `/tmp` is everybody's.
fn temp_root() -> PathBuf {
    #[cfg(target_os = "linux")]
    let name = {
        use std::os::unix::fs::MetadataExt;
        // The owner of /proc/self is the user this runs as.
        match fs::metadata("/proc/self") {
            Ok(me) => format!("yupload_uploads-{}", me.uid()),
            Err(_) => "yupload_uploads".to_string(),
        }
    };
    #[cfg(not(target_os = "linux"))]
    let name = "yupload_uploads";
    std::env::temp_dir().join(name)
}

/// The temporary videos are nobody else's business.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// [`app_temp_dir`], created.
pub fn create_app_temp_dir() -> std::io::Result<PathBuf> {
    let dir = app_temp_dir();
    create_private_dir(&dir)?;
    Ok(dir)
}

/// Where this run of the app keeps its temporary files. Created on first use.
pub fn app_temp_dir() -> PathBuf {
    temp_root().join(std::process::id().to_string())
}

/// Removes this run's temporary files.
pub fn remove_app_temp_dir() {
    if let Err(e) = fs::remove_dir_all(app_temp_dir()) {
        if e.kind() != ErrorKind::NotFound {
            tracing::warn!("Failed to remove the temporary files: {}", e);
        }
    }
}

/// Removes what a run that crashed left behind.
pub fn remove_stale_temp_files() {
    for entry in fs::read_dir(temp_root()).into_iter().flatten().flatten() {
        let path = entry.path();
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
        if path == app_temp_dir() || age.is_none_or(|age| age < STALE_TEMP_AGE) {
            continue;
        }
        let removed = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        if let Err(e) = removed {
            tracing::warn!("Failed to remove {:?}: {}", path, e);
        }
    }
}

/// A file deleted on drop, unless it is kept.
#[derive(Debug)]
pub struct TempFile {
    path: PathBuf,
    keep: bool,
}

impl TempFile {
    /// A new name in the app's temporary folder. The file itself is for the caller to write.
    pub fn new(prefix: &str, extension: &str) -> Result<Self> {
        let dir = create_app_temp_dir().context("Failed to create the temporary folder")?;
        let path = dir.join(format!("{prefix}_{}.{extension}", uuid::Uuid::new_v4()));
        Ok(Self { path, keep: false })
    }

    /// Creates an empty file under the first free name (`name`, `name-1`, `name-2`…), so that no
    /// other job can take it and no existing file is overwritten.
    pub fn reserve(dir: &Path, base_name: &str, extension: &str) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("Failed to create {dir:?}"))?;
        for attempt in 0..10_000 {
            let suffix = if attempt == 0 { String::new() } else { format!("-{attempt}") };
            let path = dir.join(format!("{base_name}{suffix}.{extension}"));
            match File::create_new(&path) {
                Ok(_) => return Ok(Self { path, keep: false }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                // Windows answers this when a folder has the name.
                Err(_) if path.is_dir() => {}
                Err(e) => return Err(e).with_context(|| format!("Failed to create {path:?}")),
            }
        }
        anyhow::bail!("Too many files named {base_name}.{extension} in {dir:?}")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keeps the file, and returns its path.
    pub fn keep(mut self) -> PathBuf {
        self.keep = true;
        self.path.clone()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Check if file size is within allowed limits
pub fn validate_file_size(path: &Path, max_size: u64) -> Result<()> {
    let metadata =
        fs::metadata(path).with_context(|| format!("Failed to get file metadata: {:?}", path))?;

    let file_size = metadata.len();

    if file_size > max_size {
        anyhow::bail!(
            "File size exceeds limit. File: {} MB, Limit: {} MB",
            file_size / 1_048_576,
            max_size / 1_048_576
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_temp_file_cleanup() {
        let temp = TempFile::new("test", "txt").unwrap();
        let path = temp.path().to_path_buf();
        fs::write(&path, b"test").unwrap();

        drop(temp);

        assert!(!path.exists());
    }

    #[test]
    fn test_temp_file_keep() {
        let temp = TempFile::new("test_keep", "txt").unwrap();
        fs::write(temp.path(), b"test").unwrap();

        let kept_path = temp.keep();

        assert!(kept_path.exists());
        fs::remove_file(&kept_path).unwrap();
    }

    #[test]
    fn a_reserved_name_is_never_given_twice() {
        let dir = app_temp_dir().join("reserve");
        let first = TempFile::reserve(&dir, "S.O.S.", "mp4").unwrap();
        let second = TempFile::reserve(&dir, "S.O.S.", "mp4").unwrap();

        assert_eq!(first.path(), dir.join("S.O.S..mp4"));
        assert_eq!(second.path(), dir.join("S.O.S.-1.mp4"));
        drop((first, second));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir(&dir).unwrap();
    }
}
