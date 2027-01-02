//! What YouTube and Discogs are asked, for the window, the tools and the headless server.

use crate::domain::discogs_models::*;
use crate::domain::youtube_models::YouTubePlaylist;
use crate::state::{discogs_client, youtube_client, DiscogsClientState, YouTubeClientState};
use crate::utils::validate_search_query;
use crate::Host;

pub async fn youtube_connected(youtube: &YouTubeClientState, host: &dyn Host) -> Result<bool, String> {
    let authenticated = youtube_client(youtube).await?.check_auth_status(host).await;
    authenticated.map_err(|e| format!("Failed to check auth status: {e}"))
}

pub async fn playlists(youtube: &YouTubeClientState, host: &dyn Host) -> Result<Vec<YouTubePlaylist>, String> {
    let playlists = youtube_client(youtube).await?.list_playlists(host).await;
    playlists.map_err(|e| format!("Failed to list playlists: {e}"))
}

pub async fn discogs_connected(discogs: &DiscogsClientState, host: &dyn Host) -> Result<bool, String> {
    let authenticated = discogs_client(discogs).await?.is_authenticated(host);
    authenticated.map_err(|e| format!("Failed to check auth status: {e}"))
}

pub async fn search_releases(
    query: &str,
    discogs: &DiscogsClientState,
    host: &dyn Host,
) -> Result<DiscogsSearchResponse, String> {
    validate_search_query(query)?;
    let found = discogs_client(discogs).await?.search_releases(query, host).await;
    found.map_err(|e| format!("Failed to search releases: {e}"))
}

pub async fn release(id: u64, discogs: &DiscogsClientState, host: &dyn Host) -> Result<DiscogsRelease, String> {
    let release = discogs_client(discogs).await?.get_release(id, host).await;
    release.map_err(|e| format!("Failed to get release: {e}"))
}

pub async fn lists(discogs: &DiscogsClientState, host: &dyn Host) -> Result<Vec<DiscogsList>, String> {
    let lists = discogs_client(discogs).await?.get_lists(host).await;
    lists.map_err(|e| format!("Failed to get your lists: {e}"))
}

pub async fn list_releases(
    id: u64,
    discogs: &DiscogsClientState,
    host: &dyn Host,
) -> Result<Vec<DiscogsListRelease>, String> {
    let releases = discogs_client(discogs).await?.get_list_releases(id, host).await;
    releases.map_err(|e| format!("Failed to get the list: {e}"))
}
