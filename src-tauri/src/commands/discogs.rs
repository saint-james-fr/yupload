use crate::domain::discogs_models::*;
use crate::host::TauriHost;
use crate::state::{discogs_client, DiscogsClientState, OAuthServerState};
use crate::utils::validate_search_query;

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
    let authenticated = discogs_client(&state).await?.is_authenticated(&TauriHost(app_handle));
    authenticated.map_err(|e| format!("Failed to check auth status: {e}"))
}

#[tauri::command]
pub async fn search_discogs_releases(
    query: String,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<DiscogsSearchResponse, String> {
    validate_search_query(&query)?;
    let found = discogs_client(&state).await?.search_releases(&query, &TauriHost(app_handle)).await;
    found.map_err(|e| format!("Failed to search releases: {e}"))
}

#[tauri::command]
pub async fn list_discogs_lists(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<Vec<DiscogsList>, String> {
    let lists = discogs_client(&state).await?.get_lists(&TauriHost(app_handle)).await;
    lists.map_err(|e| format!("Failed to get your lists: {e}"))
}

#[tauri::command]
pub async fn get_discogs_list(
    list_id: u64,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<Vec<DiscogsListRelease>, String> {
    let releases = discogs_client(&state).await?.get_list_releases(list_id, &TauriHost(app_handle)).await;
    releases.map_err(|e| format!("Failed to get the list: {e}"))
}

#[tauri::command]
pub async fn get_discogs_release(
    release_id: u64,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<DiscogsRelease, String> {
    let release = discogs_client(&state).await?.get_release(release_id, &TauriHost(app_handle)).await;
    release.map_err(|e| format!("Failed to get release: {e}"))
}

#[tauri::command]
pub async fn disconnect_discogs(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, DiscogsClientState>,
) -> Result<(), String> {
    let disconnected = discogs_client(&state).await?.disconnect(&TauriHost(app_handle));
    disconnected.map_err(|e| format!("Failed to disconnect: {e}"))
}
