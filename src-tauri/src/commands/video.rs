use crate::commands::cancel::OP_TYPE_BULK_VIDEO_CREATION;
use crate::domain::{BulkVideoRequest, BulkVideoResult, FitMode, ImageStyle};
use crate::host::TauriHost;
use crate::infrastructure::thumbnail;
use crate::state::CancellationState;
use crate::utils::predefined_backgrounds::{self, Background};
use crate::utils::{file, validate_user_path_str};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratePreviewArgs {
    /// A path, an HTTPS address or a data URL.
    image_path: String,
    width: u32,
    height: u32,
    image_style: Option<ImageStyle>,
    fit_mode: Option<FitMode>,
    background_path: Option<String>,
    background_url: Option<String>,
    background_predefined_id: Option<String>,
}

/// Runs work that blocks (decoding, FFmpeg) away from the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    let result = tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())?;
    result.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn create_bulk_videos(
    request: BulkVideoRequest,
    app_handle: tauri::AppHandle,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<BulkVideoResult, String> {
    let count = request.audio_paths.len();
    if count > file::MAX_FILES_PER_OPERATION {
        return Err(format!(
            "Cannot create more than {} videos at once. Please select fewer audio files.",
            file::MAX_FILES_PER_OPERATION
        ));
    }
    // The paths of each video are checked on its turn: a bad one must not stop the others.
    for folder in [Some(&request.output_path), request.audio_export_path.as_ref()].into_iter().flatten() {
        validate_user_path_str(folder)?;
    }

    let (cancel, item_cancels) =
        cancellation_state.lock().await.begin(OP_TYPE_BULK_VIDEO_CREATION, count)?;
    let result = crate::use_cases::create_bulk_videos(request, Arc::new(TauriHost(app_handle)), cancel, item_cancels).await;
    cancellation_state.lock().await.end(OP_TYPE_BULK_VIDEO_CREATION);
    result.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn generate_image_preview(
    app_handle: tauri::AppHandle,
    args: GeneratePreviewArgs,
) -> Result<String, String> {
    for path in [Some(&args.image_path), args.background_path.as_ref()].into_iter().flatten() {
        if !path.starts_with("data:") && !path.starts_with("https://") {
            validate_user_path_str(path)?;
        }
    }
    let predefined = args.background_predefined_id.as_deref();
    let background = predefined
        .and_then(|id| predefined_backgrounds::resolve(&TauriHost(app_handle), id))
        .or(args.background_path)
        .or(args.background_url);
    blocking(move || {
        thumbnail::generate_image_preview(
            &args.image_path,
            background.as_deref(),
            args.image_style.unwrap_or_default(),
            args.fit_mode.unwrap_or_default(),
            args.width,
            args.height,
        )
    })
    .await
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
