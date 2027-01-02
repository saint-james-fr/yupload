use crate::domain::discogs_models::*;
use crate::host::TauriHost;
use crate::state::{discogs_client, DiscogsClientState, OAuthServerState};
use crate::use_cases::accounts;

#[tauri::command]
pub async fn authenticate_discogs(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
    oauth_server: tauri::State<'_, OAuthServerState>,
) -> Result<(), String> {
    let client = discogs_client(&state).await?;
    client.authenticate(&TauriHost(app_handle), &oauth_server).await.map_err(|e| {
        tracing::error!("Discogs authentication failed: {e:#}");
        format!("Failed to authenticate: {e}")
    })
}

#[tauri::command]
pub async fn check_discogs_auth(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<bool, String> {
    accounts::discogs_connected(&state, &TauriHost(app_handle)).await
}

#[tauri::command]
pub async fn search_discogs_releases(
    query: String,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<DiscogsSearchResponse, String> {
    accounts::search_releases(&query, &state, &TauriHost(app_handle)).await
}

#[tauri::command]
pub async fn list_discogs_lists(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<Vec<DiscogsList>, String> {
    accounts::lists(&state, &TauriHost(app_handle)).await
}

#[tauri::command]
pub async fn get_discogs_list(
    list_id: u64,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<Vec<DiscogsListRelease>, String> {
    accounts::list_releases(list_id, &state, &TauriHost(app_handle)).await
}

#[tauri::command]
pub async fn get_discogs_release(
    release_id: u64,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<DiscogsRelease, String> {
    accounts::release(release_id, &state, &TauriHost(app_handle)).await
}

#[tauri::command]
pub async fn disconnect_discogs(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<(), String> {
    let disconnected = discogs_client(&state).await?.disconnect(&TauriHost(app_handle));
    disconnected.map_err(|e| format!("Failed to disconnect: {e}"))
}
