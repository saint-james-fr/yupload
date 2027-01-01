use crate::config;
use crate::domain::youtube_models::*;
use crate::infrastructure::oauth_callback::OAuthCallbackServer;
use crate::infrastructure::resumable_upload;
use crate::infrastructure::store::{delete_account_token, load_account_token, save_account_token};
use crate::utils::{timeout, token};
use anyhow::{Context, Result};
use oauth2::{
    basic::BasicClient, AuthUrl, ClientId, CsrfToken, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    TokenResponse, TokenUrl,
};
use reqwest::{Client, RequestBuilder};
use serde_json::json;
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

const YOUTUBE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const YOUTUBE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const YOUTUBE_UPLOAD_URL: &str = "https://www.googleapis.com/upload/youtube/v3/videos";
const YOUTUBE_DATA_API_BASE: &str = "https://www.googleapis.com/youtube/v3";
const TOKEN_KEY: &str = "youtube_token";
/// `videos.list` accepts at most this many ids per call.
const VIDEOS_LIST_MAX_IDS: usize = 50;

/// Sends `oauth2`'s token requests with our own `reqwest`: that crate still speaks
/// `http` 0.2. Redirects are not followed, so the code is never sent elsewhere.
async fn token_request(
    request: oauth2::HttpRequest,
) -> Result<oauth2::HttpResponse, reqwest::Error> {
    use oauth2::http;

    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout::YOUTUBE_API)
        .build()?;
    let method = reqwest::Method::from_bytes(request.method.as_str().as_bytes())
        .expect("a valid method stays valid");
    let mut builder = client.request(method, request.url.as_str()).body(request.body);
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    let response = builder.send().await?;

    let status_code = http::StatusCode::from_u16(response.status().as_u16())
        .expect("a valid status stays valid");
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            Some((
                http::header::HeaderName::from_bytes(name.as_str().as_bytes()).ok()?,
                http::header::HeaderValue::from_bytes(value.as_bytes()).ok()?,
            ))
        })
        .collect();
    Ok(oauth2::HttpResponse {
        status_code,
        headers,
        body: response.bytes().await?.to_vec(),
    })
}

/// The sentence in a Google error, or the whole answer when there is none.
pub(super) fn refusal(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|json| json["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| body.to_string())
}

fn channel_url_from_list(data: &serde_json::Value) -> Option<String> {
    data["items"][0]["id"]
        .as_str()
        .map(|id| format!("https://www.youtube.com/channel/{id}"))
}

/// Reads a successful `videos.list` answer. A video it leaves out is deleted.
fn statuses_from_videos_list(
    ids: &[String],
    data: &serde_json::Value,
) -> Result<Vec<VideoProcessingStatusResponse>> {
    let items = data["items"].as_array().context("No items in video status response")?;
    let checked_at = chrono::Utc::now().to_rfc3339();

    Ok(ids
        .iter()
        .map(|id| {
            let Some(item) = items.iter().find(|item| item["id"].as_str() == Some(id)) else {
                return VideoProcessingStatusResponse {
                    video_id: id.clone(),
                    status: VideoProcessingStatus::Deleted,
                    failure_reason: Some("Video not found on YouTube. It may have been deleted.".to_string()),
                    checked_at: checked_at.clone(),
                };
            };
            let details = &item["processingDetails"];
            // Without processingDetails (older videos), processing is over.
            let status = match details["processingStatus"].as_str() {
                Some("uploaded") => VideoProcessingStatus::Uploaded,
                Some("processing") => VideoProcessingStatus::Processing,
                Some("processed" | "succeeded") | None => VideoProcessingStatus::Processed,
                Some("failed") => VideoProcessingStatus::Failed,
                Some(other) => {
                    tracing::warn!("Unknown processing status: {}", other);
                    VideoProcessingStatus::Processing
                }
            };
            VideoProcessingStatusResponse {
                video_id: id.clone(),
                status,
                failure_reason: details["processingFailureReason"].as_str().map(str::to_string),
                checked_at: checked_at.clone(),
            }
        })
        .collect())
}

#[derive(Clone)]
pub struct YouTubeClient {
    oauth_client: BasicClient,
    http_client: Client,
    client_id: String,
}

impl YouTubeClient {
    /// Create a new YouTube client using PKCE flow (no client_secret required)
    ///
    /// According to OAuth 2.0 best practices and PKCE specification:
    /// - Desktop apps are public clients and should NOT store secrets
    /// - PKCE eliminates the need for client_secret
    ///
    /// IMPORTANT: When creating OAuth client in Google Cloud Console, use "UWP" (Universal Windows Platform)
    /// type instead of "Desktop app" type. The "Desktop app" type incorrectly requires client_secret even
    /// with PKCE (Google's quirk), while UWP type correctly supports PKCE-only flow.
    pub fn new(client_id: String) -> Result<Self> {
        let client_id_oauth = ClientId::new(client_id.clone());
        let auth_url =
            AuthUrl::new(config::youtube_endpoint(YOUTUBE_AUTH_URL)).context("Invalid authorization URL")?;
        let token_url =
            TokenUrl::new(config::youtube_endpoint(YOUTUBE_TOKEN_URL)).context("Invalid token URL")?;

        // Create OAuth client without client_secret (PKCE-only flow)
        // Redirect URI will be set dynamically during authentication
        let oauth_client = BasicClient::new(
            client_id_oauth,
            None, // No client_secret - PKCE-only flow
            auth_url,
            Some(token_url),
        );

        let http_client = Client::builder()
            .timeout(timeout::YOUTUBE_API)
            .build()
            .context("Failed to create HTTP client")?;

        Ok(Self {
            oauth_client,
            http_client,
            client_id,
        })
    }

    pub async fn authenticate(
        &self,
        app_handle: &tauri::AppHandle,
        callback_server: &OAuthCallbackServer,
    ) -> Result<()> {
        let redirect_uri = callback_server.redirect_uri();
        let oauth_client = self
            .oauth_client
            .clone()
            .set_redirect_uri(RedirectUrl::new(redirect_uri.clone()).context("Invalid redirect URL")?);
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
        let (auth_url, state) = oauth_client
            .authorize_url(CsrfToken::new_random)
            .set_pkce_challenge(pkce_challenge)
            .add_scope(Scope::new("https://www.googleapis.com/auth/youtube.upload".to_string()))
            .add_scope(Scope::new("https://www.googleapis.com/auth/youtube".to_string()))
            .url();

        let sign_in = callback_server.begin(state.secret());
        app_handle
            .opener()
            .open_url(auth_url, None::<&str>)
            .context("Failed to open the browser")?;
        let code = sign_in.finish().await?;
        self.exchange_code(oauth_client, code, pkce_verifier, app_handle).await
    }

    async fn exchange_code(
        &self,
        oauth_client: BasicClient,
        code: String,
        pkce_verifier: PkceCodeVerifier,
        app_handle: &tauri::AppHandle,
    ) -> Result<()> {
        let token = oauth_client
            .exchange_code(oauth2::AuthorizationCode::new(code))
            .set_pkce_verifier(pkce_verifier)
            .request_async(token_request)
            .await
            .map_err(|e| match e {
                oauth2::RequestTokenError::ServerResponse(err) => {
                    let description = err.error_description().map_or("No description", |d| d.as_str());
                    anyhow::anyhow!("Google refused the sign-in: {} - {description}", err.error())
                }
                other => anyhow::Error::from(other).context("Failed to finish the sign-in"),
            })?;

        let token = AuthToken {
            access_token: token.access_token().secret().to_string(),
            refresh_token: token.refresh_token().map(|rt| rt.secret().to_string()),
            expires_at: token.expires_in().map(|d| chrono::Utc::now().timestamp() + d.as_secs() as i64),
            token_type: "Bearer".to_string(),
        };
        save_account_token(app_handle, TOKEN_KEY, &token)
    }

    async fn get_valid_token(&self, app_handle: &tauri::AppHandle) -> Result<String> {
        let token: AuthToken = load_account_token(app_handle, TOKEN_KEY)?
            .ok_or_else(|| ConnectionExpired("No token found. Please authenticate first.".to_string()))?;
        if !is_expired(&token) {
            return Ok(token.access_token);
        }
        self.refresh_access_token(token, app_handle).await
    }

    /// Gets a new access token. Only a refusal by Google ends the connection: without a network, or
    /// when Google has a problem, the stored one stays and the caller can try again.
    async fn refresh_access_token(&self, mut token: AuthToken, app_handle: &tauri::AppHandle) -> Result<String> {
        let Some(refresh_token) = token.refresh_token.clone() else {
            return Err(self.end_connection("no refresh token", app_handle));
        };
        let response = self
            .http_client
            .post(config::youtube_endpoint(YOUTUBE_TOKEN_URL))
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("refresh_token", &refresh_token),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await
            .context("Failed to send refresh token request")?;

        let status = response.status();
        let body = response.text().await.context("Failed to read refresh token response")?;
        let data: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        if !status.is_success() {
            let error = data["error"].as_str().unwrap_or("unknown_error");
            if error == "invalid_grant" {
                return Err(self.end_connection(error, app_handle));
            }
            let description = data["error_description"].as_str().unwrap_or("No description provided");
            anyhow::bail!("Failed to refresh token (HTTP {status}): {error}: {description}");
        }

        let access_token = data["access_token"].as_str().context("No access_token in refresh response")?;
        token.access_token = access_token.to_string();
        token.expires_at =
            data["expires_in"].as_i64().map(|seconds| chrono::Utc::now().timestamp() + seconds);
        if let Some(rotated) = data["refresh_token"].as_str() {
            token.refresh_token = Some(rotated.to_string());
        }
        save_account_token(app_handle, TOKEN_KEY, &token)?;
        Ok(token.access_token)
    }

    /// Forgets a token Google no longer accepts.
    fn end_connection(&self, reason: &str, app_handle: &tauri::AppHandle) -> anyhow::Error {
        tracing::warn!("The YouTube connection ended: {reason}");
        if let Err(e) = self.disconnect(app_handle) {
            tracing::error!("Failed to clear invalid token: {e}");
        }
        ConnectionExpired(format!(
            "Your YouTube connection has expired. Please reconnect your YouTube account in Settings. ({reason})"
        ))
        .into()
    }

    /// Sends a request to the Data API and returns its JSON answer.
    async fn call(&self, request: RequestBuilder, app_handle: &tauri::AppHandle) -> Result<serde_json::Value> {
        let token = self.get_valid_token(app_handle).await?;
        let response = request.bearer_auth(token).send().await.context("Failed to reach YouTube")?;
        let status = response.status();
        let body = response.text().await.context("Failed to read the answer of YouTube")?;
        anyhow::ensure!(status.is_success(), "YouTube answered HTTP {status}: {}", refusal(&body));
        serde_json::from_str(&body).context("Failed to parse the answer of YouTube")
    }

    fn api_url(&self, path: &str) -> String {
        format!("{}/{path}", config::youtube_endpoint(YOUTUBE_DATA_API_BASE))
    }

    /// `on_progress` receives the percentage the server has confirmed.
    pub async fn upload_video(
        &self,
        request: &VideoUploadRequest,
        app_handle: &tauri::AppHandle,
        cancel: &CancellationToken,
        on_progress: impl Fn(u64),
    ) -> Result<VideoUploadResult> {
        let access_token = self.get_valid_token(app_handle).await?;

        // Step 1: Open the video, which is sent in chunks
        let mut video = tokio::fs::File::open(&request.video_path)
            .await
            .with_context(|| format!("Failed to read video file: {}", request.video_path))?;
        let video_size = video.metadata().await?.len();

        // Step 2: Create metadata JSON
        let mut status = json!({
            "privacyStatus": request.privacy_status,
            "selfDeclaredMadeForKids": request.self_declared_made_for_kids
        });
        // Scheduling: publishAt only valid when privacy is "private"
        if request.privacy_status == "private" {
            if let Some(ref publish_at) = request.publish_at {
                if !publish_at.is_empty() {
                    status["publishAt"] = json!(publish_at);
                }
            }
        }

        let metadata = json!({
            "snippet": {
                "title": request.title,
                "description": request.description,
                "tags": request.tags,
                "categoryId": request.category_id
            },
            "status": status
        });

        // Step 3: Upload using resumable upload protocol
        // First, initialize the upload
        let init_response = self
            .http_client
            .post(format!(
                "{}?uploadType=resumable&part=snippet,status",
                config::youtube_endpoint(YOUTUBE_UPLOAD_URL)
            ))
            .header("Authorization", format!("Bearer {}", access_token))
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Type", "video/*")
            .header("X-Upload-Content-Length", video_size)
            .json(&metadata)
            .send()
            .await
            .context("Failed to initialize upload")?;

        let init_status = init_response.status();
        if !init_status.is_success() {
            let error_text = init_response.text().await.unwrap_or_default();
            tracing::error!(
                "Failed to initialize YouTube upload: HTTP {} - {}",
                init_status,
                error_text
            );
            anyhow::bail!("YouTube refused the video: {}", refusal(&error_text));
        }

        let upload_url = init_response
            .headers()
            .get("Location")
            .and_then(|h| h.to_str().ok())
            .context("No upload URL in response")?
            .to_string();

        // Step 4: Upload the video file
        let upload_response = resumable_upload::send_file(
            &self.http_client,
            &upload_url,
            &mut video,
            resumable_upload::CHUNK_SIZE,
            // A long upload can outlive the access token.
            || self.get_valid_token(app_handle),
            cancel,
            |sent, total| on_progress(sent * 100 / total),
        )
        .await?;

        let response_json: serde_json::Value = upload_response
            .json()
            .await
            .context("Failed to parse upload response")?;

        let video_id = response_json["id"]
            .as_str()
            .context("No video ID in response")?
            .to_string();

        tracing::info!("YouTube video uploaded successfully: {}", video_id);

        let mut result = VideoUploadResult::new(video_id);
        if let Some(playlist_id) = request.playlist_id.as_deref().filter(|id| !id.is_empty()) {
            if let Err(e) = self.add_video_to_playlist(playlist_id, &result.video_id, app_handle).await {
                // The video is published: the user must know, but it did not fail.
                tracing::error!("Failed to add video to playlist: {e:#}");
                result.warning = Some(format!("Published, but not added to the playlist: {e}"));
            }
        }
        Ok(result)
    }

    /// List the authenticated user's playlists (for "add to playlist").
    pub async fn list_playlists(&self, app_handle: &tauri::AppHandle) -> Result<Vec<YouTubePlaylist>> {
        let mut playlists = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let request = self
                .http_client
                .get(self.api_url("playlists"))
                .query(&[("part", "snippet,id"), ("mine", "true"), ("maxResults", "50")])
                .query(&page.as_ref().map(|page| [("pageToken", page)]));
            let data = self.call(request, app_handle).await?;
            let items = data["items"].as_array().context("No items in playlists response")?;
            playlists.extend(items.iter().filter_map(|item| {
                Some(YouTubePlaylist {
                    id: item["id"].as_str()?.to_string(),
                    title: item["snippet"]["title"].as_str().unwrap_or_default().to_string(),
                })
            }));
            page = data["nextPageToken"].as_str().map(str::to_string);
            if page.is_none() {
                return Ok(playlists);
            }
        }
    }

    /// Web address of the authenticated user's channel. `None` for an account without one.
    pub async fn channel_url(&self, app_handle: &tauri::AppHandle) -> Result<Option<String>> {
        let request = self.http_client.get(self.api_url("channels")).query(&[("part", "id"), ("mine", "true")]);
        Ok(channel_url_from_list(&self.call(request, app_handle).await?))
    }

    /// Add an uploaded video to a playlist (playlistItems.insert).
    async fn add_video_to_playlist(
        &self,
        playlist_id: &str,
        video_id: &str,
        app_handle: &tauri::AppHandle,
    ) -> Result<()> {
        let request = self.http_client.post(self.api_url("playlistItems")).query(&[("part", "snippet")]).json(&json!({
            "snippet": {
                "playlistId": playlist_id,
                "resourceId": { "kind": "youtube#video", "videoId": video_id }
            }
        }));
        self.call(request, app_handle).await.map(|_| ())
    }

    /// One status per id, in order, using as few `videos.list` calls as possible.
    pub async fn check_video_processing_statuses(
        &self,
        video_ids: &[String],
        app_handle: &tauri::AppHandle,
    ) -> Result<Vec<VideoProcessingStatusResponse>> {
        let mut statuses = Vec::with_capacity(video_ids.len());
        for ids in video_ids.chunks(VIDEOS_LIST_MAX_IDS) {
            let request = self
                .http_client
                .get(self.api_url("videos"))
                .query(&[("part", "processingDetails"), ("id", &ids.join(","))]);
            statuses.extend(statuses_from_videos_list(ids, &self.call(request, app_handle).await?)?);
        }
        Ok(statuses)
    }

    /// Whether the account can be used. Refreshes an old token, to know if Google still accepts it.
    pub async fn check_auth_status(&self, app_handle: &tauri::AppHandle) -> Result<bool> {
        let Some(token) = load_account_token::<AuthToken>(app_handle, TOKEN_KEY)? else {
            return Ok(false);
        };
        if !is_expired(&token) {
            return Ok(true);
        }
        let refreshed = self.refresh_access_token(token, app_handle).await;
        Ok(refreshed.inspect_err(|e| tracing::warn!("YouTube token not refreshed: {e:#}")).is_ok())
    }

    /// Clear/disconnect tokens
    pub fn disconnect(&self, app_handle: &tauri::AppHandle) -> Result<()> {
        delete_account_token(app_handle, TOKEN_KEY)
    }
}

/// True shortly before the end too, so that a token does not expire on its way.
fn is_expired(token: &AuthToken) -> bool {
    token.expires_at.is_some_and(|end| chrono::Utc::now().timestamp() >= end - token::EXPIRY_BUFFER_SECS)
}

#[cfg(test)]
mod tests {
    /// Answers one token request. Returns its address and the form it received.
    async fn token_endpoint(
        status: u16,
        body: &'static str,
    ) -> (String, tokio::sync::oneshot::Receiver<String>) {
        use http_body_util::BodyExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/token", listener.local_addr().unwrap());
        let (sent, received) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let sent = std::sync::Mutex::new(Some(sent));
            let service = hyper::service::service_fn(
                move |request: hyper::Request<hyper::body::Incoming>| {
                    let sent = sent.lock().unwrap().take();
                    async move {
                        let form = request.into_body().collect().await?.to_bytes();
                        let _ = sent.unwrap().send(String::from_utf8_lossy(&form).into_owned());
                        Ok::<_, hyper::Error>(
                            hyper::Response::builder()
                                .status(status)
                                .header("Content-Type", "application/json")
                                .body(http_body_util::Full::new(bytes::Bytes::from(body)))
                                .unwrap(),
                        )
                    }
                },
            );
            hyper::server::conn::http1::Builder::new()
                .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                .await
                .unwrap();
        });
        (url, received)
    }

    fn oauth_client(token_url: String) -> oauth2::basic::BasicClient {
        oauth2::basic::BasicClient::new(
            oauth2::ClientId::new("demo-client".into()),
            None,
            oauth2::AuthUrl::new("http://127.0.0.1/auth".into()).unwrap(),
            Some(oauth2::TokenUrl::new(token_url).unwrap()),
        )
    }

    #[tokio::test]
    async fn exchanges_a_code_for_tokens_with_the_pkce_verifier() {
        use oauth2::TokenResponse;

        let (url, form) = token_endpoint(
            200,
            r#"{"access_token":"at","refresh_token":"rt","token_type":"Bearer","expires_in":3600}"#,
        )
        .await;

        let token = oauth_client(url)
            .exchange_code(oauth2::AuthorizationCode::new("the-code".into()))
            .set_pkce_verifier(oauth2::PkceCodeVerifier::new("the-verifier".into()))
            .request_async(super::token_request)
            .await
            .unwrap();

        assert_eq!(token.access_token().secret(), "at");
        assert_eq!(token.refresh_token().unwrap().secret(), "rt");
        let form = form.await.unwrap();
        for field in ["grant_type=authorization_code", "code=the-code", "code_verifier=the-verifier"] {
            assert!(form.contains(field), "missing {field}");
        }
    }

    #[tokio::test]
    async fn reports_what_the_token_endpoint_refused() {
        let (url, _form) = token_endpoint(400, r#"{"error":"invalid_grant"}"#).await;

        let refused = oauth_client(url)
            .exchange_code(oauth2::AuthorizationCode::new("used-code".into()))
            .request_async(super::token_request)
            .await
            .unwrap_err();

        match refused {
            oauth2::RequestTokenError::ServerResponse(error) => {
                assert_eq!(error.error().to_string(), "invalid_grant")
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn a_refusal_shows_the_sentence_of_google() {
        let body = r#"{"error": {"code": 400, "message": "The user has exceeded the number of videos."}}"#;
        assert_eq!(refusal(body), "The user has exceeded the number of videos.");
        assert_eq!(refusal("Bad gateway"), "Bad gateway");
    }

    #[test]
    fn channel_url_comes_from_the_first_channel() {
        let listed = serde_json::json!({ "items": [{ "id": "UCdemo" }] });
        assert_eq!(
            super::channel_url_from_list(&listed).as_deref(),
            Some("https://www.youtube.com/channel/UCdemo")
        );
        // An account without a channel gets no `items` at all.
        assert_eq!(super::channel_url_from_list(&serde_json::json!({})), None);
    }

    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn a_video_missing_from_the_answer_is_deleted() {
        let body = json!({"items":[
            {"id":"b","processingDetails":{"processingStatus":"succeeded"}},
            {"id":"c","processingDetails":{"processingStatus":"failed","processingFailureReason":"transcodeFailed"}}
        ]});

        let statuses = statuses_from_videos_list(&ids(&["a", "b", "c"]), &body).unwrap();

        let got: Vec<_> = statuses.iter().map(|s| (s.video_id.as_str(), s.status.clone())).collect();
        assert_eq!(
            got,
            vec![
                ("a", VideoProcessingStatus::Deleted),
                ("b", VideoProcessingStatus::Processed),
                ("c", VideoProcessingStatus::Failed),
            ]
        );
        assert_eq!(statuses[2].failure_reason.as_deref(), Some("transcodeFailed"));
    }

    /// An answer without `items` (an error, such as a used-up quota) says nothing about the videos.
    #[test]
    fn an_error_does_not_mean_deleted() {
        let quota = json!({ "error": { "code": 403, "errors": [{ "reason": "quotaExceeded" }] } });
        assert!(statuses_from_videos_list(&ids(&["a"]), &quota).is_err());
    }
}
