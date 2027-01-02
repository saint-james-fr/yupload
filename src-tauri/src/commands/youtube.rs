use crate::domain::youtube_models::*;
use crate::host::TauriHost;
use crate::state::{youtube_client, CancellationState, OAuthServerState, YouTubeClientState};
use crate::use_cases::upload::upload_videos;

#[tauri::command]
pub async fn authenticate_youtube(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
    oauth_server: tauri::State<'_, OAuthServerState>,
) -> Result<(), String> {
    let client = youtube_client(&state).await?;
    client.authenticate(&TauriHost(app_handle), &oauth_server).await.map_err(|e| {
        tracing::error!("YouTube authentication failed: {e:#}");
        format!("Failed to authenticate: {e}")
    })
}

#[tauri::command]
pub async fn check_youtube_auth(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<bool, String> {
    let authenticated = youtube_client(&state).await?.check_auth_status(&TauriHost(app_handle)).await;
    authenticated.map_err(|e| format!("Failed to check auth status: {e}"))
}

#[tauri::command]
pub async fn list_youtube_playlists(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Vec<YouTubePlaylist>, String> {
    let playlists = youtube_client(&state).await?.list_playlists(&TauriHost(app_handle)).await;
    playlists.map_err(|e| format!("Failed to list playlists: {e}"))
}

#[tauri::command]
pub async fn get_youtube_channel_url(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Option<String>, String> {
    let url = youtube_client(&state).await?.channel_url(&TauriHost(app_handle)).await;
    url.map_err(|e| format!("Failed to read the channel: {e}"))
}

#[tauri::command]
pub async fn disconnect_youtube(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<(), String> {
    let disconnected = youtube_client(&state).await?.disconnect(&TauriHost(app_handle));
    disconnected.map_err(|e| format!("Failed to disconnect: {e}"))
}

#[tauri::command]
pub async fn check_video_processing_statuses(
    video_ids: Vec<String>,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Vec<VideoProcessingStatusResponse>, String> {
    let statuses = youtube_client(&state).await?.check_video_processing_statuses(&video_ids, &TauriHost(app_handle)).await;
    statuses.map_err(|e| format!("Failed to check video processing status: {e}"))
}

#[tauri::command]
pub async fn upload_bulk_videos_to_youtube(
    request: BulkVideoUploadRequest,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<BulkVideoUploadResult, String> {
    upload_videos(request, &TauriHost(app_handle), &state, &cancellation_state).await
}
