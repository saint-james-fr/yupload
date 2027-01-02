use crate::domain::{FileInfo, FolderContents};
use crate::utils::file::MAX_DEPTH;
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

/// Adds the files of `folder` and its subfolders to `contents`. Names starting with a dot are
/// skipped: on a drive shared with a Mac, each `track.wav` has a `._track.wav` beside it.
fn collect(folder: &Path, depth: u32, contents: &mut FolderContents) -> Result<()> {
    let entries = fs::read_dir(folder)
        .with_context(|| format!("Failed to read directory: {}", folder.display()))?;

    for path in entries.flatten().map(|entry| entry.path()) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        // A link to a folder could loop.
        if name.starts_with('.') || path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            if depth < MAX_DEPTH {
                // One folder without permission must not hide the others.
                if let Err(e) = collect(&path, depth + 1, contents) {
                    tracing::warn!("Skipped a folder: {e:#}");
                }
            }
            continue;
        }
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
        let files = match extension.as_str() {
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" => &mut contents.images,
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "aif" | "aiff" => &mut contents.audios,
            "mp4" | "mov" | "avi" | "mkv" | "webm" | "m4v" | "flv" | "wmv" => &mut contents.videos,
            _ => continue,
        };
        files.push(FileInfo { path: path.to_string_lossy().into_owned(), name: name.to_string() });
    }
    Ok(())
}

pub fn list_folder_contents(folder_path: &str) -> Result<FolderContents> {
    let mut contents = FolderContents { images: vec![], audios: vec![], videos: vec![] };
    collect(Path::new(folder_path), 0, &mut contents)?;

    // The disk returns entries in no useful order, and a release has a track order.
    // ponytail: plain name order, so unpadded "10" comes before "2"; natural sort if reported.
    for files in [&mut contents.images, &mut contents.audios, &mut contents.videos] {
        files.sort_by_cached_key(|file| file.path.to_lowercase());
    }
    Ok(contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_lists_its_files_by_name_whatever_the_disk_order() {
        let dir = std::env::temp_dir().join(format!("yupload-order-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Side B")).unwrap();
        for name in ["04 d.wav", "01 a.wav", "Side B/05 e.wav", "03 C.wav", "02 b.wav", "._01 a.wav", "notes.txt"] {
            std::fs::write(dir.join(name), "").unwrap();
        }

        let contents = list_folder_contents(dir.to_str().unwrap()).unwrap();

        let names: Vec<_> = contents.audios.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["01 a.wav", "02 b.wav", "03 C.wav", "04 d.wav", "05 e.wav"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_subfolder_does_not_hide_the_others() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("yupload-denied-{}", std::process::id()));
        let denied = dir.join("denied");
        std::fs::create_dir_all(&denied).unwrap();
        std::fs::write(dir.join("a.aiff"), "").unwrap();
        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o000)).unwrap();

        let contents = list_folder_contents(dir.to_str().unwrap()).unwrap();

        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(contents.audios.len(), 1);
        assert!(list_folder_contents("/nowhere/at/all").is_err());
    }
}
