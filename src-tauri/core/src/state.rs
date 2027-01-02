use crate::utils::cancellations::Cancellations;
use crate::config;
use crate::infrastructure::{DiscogsClient, OAuthCallbackServer, YouTubeClient};
use std::sync::Arc;
use tokio::sync::Mutex;

pub type YouTubeClientState = Arc<Mutex<Option<YouTubeClient>>>;
pub type DiscogsClientState = Arc<Mutex<Option<DiscogsClient>>>;
pub type OAuthServerState = Arc<OAuthCallbackServer>;
pub type CancellationState = Arc<Mutex<Cancellations>>;

/// The shared client, created on first use. Returns a copy, so that no command keeps the others
/// waiting on the lock during a request.
pub async fn youtube_client(state: &YouTubeClientState) -> Result<YouTubeClient, String> {
    let mut shared = state.lock().await;
    if shared.is_none() {
        let client = YouTubeClient::new(config::get_youtube_client_id())
            .map_err(|e| format!("Failed to initialize YouTube client: {e}"))?;
        *shared = Some(client);
    }
    Ok(shared.clone().expect("just created"))
}

/// Same as [`youtube_client`].
pub async fn discogs_client(state: &DiscogsClientState) -> Result<DiscogsClient, String> {
    let mut shared = state.lock().await;
    if shared.is_none() {
        // The getters below panic: a build without Discogs keys must get an error instead.
        if !config::has_discogs_credentials() {
            return Err("Discogs is not configured in this build".to_string());
        }
        let client =
            DiscogsClient::new(config::get_discogs_consumer_key(), config::get_discogs_consumer_secret())
                .map_err(|e| format!("Failed to initialize Discogs client: {e}"))?;
        *shared = Some(client);
    }
    Ok(shared.clone().expect("just created"))
}
