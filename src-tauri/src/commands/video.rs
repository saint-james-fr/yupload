use crate::domain::{BulkVideoRequest, BulkVideoResult};
use crate::host::TauriHost;
use crate::infrastructure::thumbnail;
use crate::use_cases::preview::{preview, PreviewArgs};
use crate::utils::blocking;
use crate::state::CancellationState;
use crate::use_cases::jobs;
use crate::utils::predefined_backgrounds::{self, Background};
use crate::utils::validate_user_path_str;
use std::sync::Arc;

#[tauri::command]
pub async fn create_bulk_videos(
    request: BulkVideoRequest,
    app_handle: tauri::AppHandle,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<BulkVideoResult, String> {
    jobs::create_videos(request, Arc::new(TauriHost(app_handle)), &cancellation_state).await
}

#[tauri::command]
pub async fn generate_image_preview(app_handle: tauri::AppHandle, args: PreviewArgs) -> Result<String, String> {
    preview(args, &TauriHost(app_handle)).await
}

#[tauri::command]
pub async fn list_predefined_backgrounds(app_handle: tauri::AppHandle) -> Vec<Background> {
    predefined_backgrounds::list_bundled(&TauriHost(app_handle))
}

#[tauri::command]
pub async fn list_user_backgrounds(app_handle: tauri::AppHandle) -> Vec<Background> {
    predefined_backgrounds::list_user(&TauriHost(app_handle))
}

#[tauri::command]
pub async fn save_predefined_background(
    app_handle: tauri::AppHandle,
    image_path: String,
) -> Result<String, String> {
    validate_user_path_str(&image_path)?;
    predefined_backgrounds::save(&TauriHost(app_handle), &image_path)
}

#[tauri::command]
pub async fn generate_image_thumbnail(image_path: String, size: u32) -> Result<String, String> {
    validate_user_path_str(&image_path)?;
    blocking(move || thumbnail::generate_image_thumbnail(&image_path, size)).await
}

#[tauri::command]
pub async fn generate_video_thumbnail(
    video_path: String,
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    validate_user_path_str(&video_path)?;
    blocking(move || thumbnail::generate_video_thumbnail(&video_path, &TauriHost(app_handle))).await
}
