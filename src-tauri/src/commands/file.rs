use crate::domain::FolderContents;
use crate::infrastructure::file_handler;
use crate::utils::{app_temp_dir, validate_user_path_str};
use std::path::Path;

#[tauri::command]
pub async fn list_folder_contents(folder_path: String) -> Result<FolderContents, String> {
    validate_user_path_str(&folder_path)?;
    file_handler::list_folder_contents(&folder_path).map_err(|e| {
        tracing::error!("Failed to list a folder: {e:#}");
        format!("{e:#}")
    })
}

#[tauri::command]
pub async fn fetch_image_as_data_url(url: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || crate::utils::fetch_image_as_data_url(&url))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

/// Where the videos that are not kept wait for their upload.
#[tauri::command]
pub async fn get_temp_dir() -> Result<String, String> {
    let dir = app_temp_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp directory: {e}"))?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Deletes videos made in the app's temporary folder. Any other path is refused.
#[tauri::command]
pub async fn cleanup_temp_videos(paths: Vec<String>) -> Result<(), String> {
    let errors: Vec<String> = paths.iter().filter_map(|path| delete_temp_file(path).err()).collect();
    if errors.is_empty() {
        return Ok(());
    }
    tracing::error!("Temp video cleanup: {}", errors.join("; "));
    Err(errors.join("; "))
}

fn delete_temp_file(path: &str) -> Result<(), String> {
    validate_user_path_str(path)?;
    if !Path::new(path).starts_with(app_temp_dir()) {
        return Err(format!("Not a temporary file: {path}"));
    }
    std::fs::remove_file(path).map_err(|e| format!("Failed to delete {path}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::delete_temp_file;
    use crate::utils::{app_temp_dir, TempFile};

    #[test]
    fn only_files_of_the_temporary_folder_are_deleted() {
        let kept = std::env::temp_dir().join(format!("yupload-kept-{}.mp4", std::process::id()));
        std::fs::write(&kept, "mine").unwrap();
        let climbing = app_temp_dir().join("../..").join(kept.file_name().unwrap());
        for refused in [&kept, &climbing] {
            assert!(delete_temp_file(refused.to_str().unwrap()).is_err(), "{refused:?}");
        }
        assert!(kept.exists());
        std::fs::remove_file(&kept).unwrap();

        let video = TempFile::new("video", "mp4").unwrap();
        std::fs::write(video.path(), "video").unwrap();
        delete_temp_file(video.path().to_str().unwrap()).unwrap();
        assert!(!video.path().exists());
    }
}
