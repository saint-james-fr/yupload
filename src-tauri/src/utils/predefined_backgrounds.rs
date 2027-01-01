//! Background images for the custom-background style: the ones shipped in resources/backgrounds/
//! and the ones the user imported. Both are found by listing a folder.

use std::path::{Path, PathBuf};
use std::{fs, io};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};

const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif"];

/// (id, label, absolute path). The id is the file name without its extension.
pub type Background = (String, String, String);

/// The backgrounds shipped with the app. In dev the resources may not be copied yet: the source
/// folder is used instead.
fn bundled_dir(app_handle: &AppHandle) -> PathBuf {
    let source = || Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/backgrounds");
    let bundled = app_handle.path().resolve("resources/backgrounds", BaseDirectory::Resource);
    bundled.ok().filter(|dir| dir.is_dir()).unwrap_or_else(source)
}

/// The backgrounds the user imported.
pub fn user_dir(app_handle: &AppHandle) -> Result<PathBuf, String> {
    let data = app_handle.path().app_data_dir();
    data.map(|dir| dir.join("backgrounds")).map_err(|e| format!("No application data folder: {e}"))
}

fn is_image(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    IMAGE_EXTENSIONS.contains(&extension.as_str())
}

fn stem_to_label(stem: &str) -> String {
    stem.replace(['-', '_'], " ")
        .split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().chain(c).collect(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn list(dir: &Path) -> Vec<Background> {
    let mut found: Vec<Background> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_image(path))
        .filter_map(|path| {
            let stem = path.file_stem()?.to_str()?;
            Some((stem.to_string(), stem_to_label(stem), path.to_string_lossy().into_owned()))
        })
        .collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

pub fn list_bundled(app_handle: &AppHandle) -> Vec<Background> {
    list(&bundled_dir(app_handle))
}

pub fn list_user(app_handle: &AppHandle) -> Vec<Background> {
    user_dir(app_handle).map(|dir| list(&dir)).unwrap_or_default()
}

/// The path of a background from its id, shipped or imported.
pub fn resolve(app_handle: &AppHandle, id: &str) -> Option<String> {
    let all = list_bundled(app_handle).into_iter().chain(list_user(app_handle));
    all.into_iter().find(|(found, ..)| found == id).map(|(.., path)| path)
}

/// Copies an image to the user's backgrounds and returns its id.
pub fn save(app_handle: &AppHandle, source: &str) -> Result<String, String> {
    let taken: Vec<String> =
        list_bundled(app_handle).into_iter().chain(list_user(app_handle)).map(|(id, ..)| id).collect();
    import(Path::new(source), &user_dir(app_handle)?, &taken)
}

/// The id is the name without its extension: `a.jpg` and `a.png` would be the same background.
fn import(source: &Path, dir: &Path, taken: &[String]) -> Result<String, String> {
    if !source.is_file() || !is_image(source) {
        return Err(format!("Not a supported image file: {}", source.display()));
    }
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let extension = source.extension().and_then(|e| e.to_str()).unwrap_or("png");
    let id = (0..)
        .map(|n| if n == 0 { stem.to_string() } else { format!("{stem}_{n}") })
        .find(|id| !taken.contains(id))
        .expect("numbers never run out");

    let copied: io::Result<u64> = fs::create_dir_all(dir)
        .and_then(|()| fs::copy(source, dir.join(format!("{id}.{extension}"))));
    copied.map_err(|e| format!("Failed to copy the background: {e}"))?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_imports_of_the_same_name_keep_separate_ids() {
        let dir = std::env::temp_dir().join(format!("yupload-backgrounds-{}", std::process::id()));
        let library = dir.join("library");
        fs::create_dir_all(&dir).unwrap();
        for name in ["old-wall.jpg", "old-wall.png", "notes.txt"] {
            fs::write(dir.join(name), name).unwrap();
        }
        let ids = || list(&library).into_iter().map(|(id, ..)| id).collect::<Vec<_>>();

        assert_eq!(import(&dir.join("old-wall.jpg"), &library, &ids()).unwrap(), "old-wall");
        assert_eq!(import(&dir.join("old-wall.png"), &library, &ids()).unwrap(), "old-wall_1");
        assert!(import(&dir.join("notes.txt"), &library, &ids()).is_err());

        let listed = list(&library);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1].1, "Old Wall 1");
        assert_eq!(fs::read_to_string(&listed[1].2).unwrap(), "old-wall.png");
        fs::remove_dir_all(dir).ok();
    }
}
