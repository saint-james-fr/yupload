use crate::domain::discogs_models::*;
use crate::infrastructure::oauth_callback::OAuthCallbackServer;
use crate::infrastructure::store::{delete_account_token, load_account_token, save_account_token};
use crate::utils::{rate_limit, timeout};
use anyhow::{Context, Result};
use base64::{engine::general_purpose, Engine as _};
use hmac::{Hmac, Mac};
use rand::RngCore;
use reqwest::{Client, Method, Response};
use sha1::Sha1;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri_plugin_opener::OpenerExt;
use url::form_urlencoded;

type HmacSha1 = Hmac<Sha1>;

const DISCOGS_API_BASE: &str = "https://api.discogs.com";
const DISCOGS_REQUEST_TOKEN_URL: &str = "https://api.discogs.com/oauth/request_token";
const DISCOGS_AUTHORIZE_URL: &str = "https://www.discogs.com/oauth/authorize";
const DISCOGS_ACCESS_TOKEN_URL: &str = "https://api.discogs.com/oauth/access_token";
const TOKEN_KEY: &str = "discogs_token";

/// What Discogs last said is left of its 60 requests per minute, and when.
#[derive(Default)]
struct RateLimiter(Mutex<Option<(u32, Instant)>>);

impl RateLimiter {
    /// How long to wait before the next request: until the window in which few were left is over.
    fn delay(&self, now: Instant) -> Duration {
        match *self.lock() {
            Some((remaining, since)) if remaining < rate_limit::DISCOGS_WAIT_THRESHOLD => {
                (since + rate_limit::DISCOGS_WINDOW).saturating_duration_since(now)
            }
            _ => Duration::ZERO,
        }
    }

    fn update(&self, response: &Response) {
        let remaining = response.headers().get("X-Discogs-RateLimit-Remaining");
        if let Some(remaining) = remaining.and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()) {
            *self.lock() = Some((remaining, Instant::now()));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(u32, Instant)>> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Cheap to clone: the copies share the rate limit, and read the token from the store.
#[derive(Clone)]
pub struct DiscogsClient {
    consumer_key: String,
    consumer_secret: String,
    http_client: Client,
    rate_limiter: Arc<RateLimiter>,
}

impl DiscogsClient {
    pub fn new(consumer_key: String, consumer_secret: String) -> Result<Self> {
        let http_client = Client::builder()
            .timeout(timeout::DISCOGS_API)
            .user_agent(concat!("yupload/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("Failed to create HTTP client")?;
        Ok(Self { consumer_key, consumer_secret, http_client, rate_limiter: Arc::default() })
    }

    /// OAuth 1.0a signature (RFC 5849). `url` has no query: its parameters are in `params`.
    fn sign(&self, method: &Method, url: &str, mut params: Vec<(String, String)>, token_secret: &str) -> String {
        params.sort();
        let base =
            format!("{method}&{}&{}", percent_encode(url), percent_encode(&query_string(&params)));
        let key = format!("{}&{}", percent_encode(&self.consumer_secret), percent_encode(token_secret));
        let mut mac = HmacSha1::new_from_slice(key.as_bytes()).expect("HMAC can take key of any size");
        mac.update(base.as_bytes());
        general_purpose::STANDARD.encode(mac.finalize().into_bytes())
    }

    /// Sends a signed request. `oauth` completes the OAuth parameters of the header.
    async fn send(
        &self,
        method: Method,
        url: &str,
        query: &[(String, String)],
        oauth: &[(&str, &str)],
        token_secret: &str,
    ) -> Result<String> {
        let delay = self.rate_limiter.delay(Instant::now());
        if !delay.is_zero() {
            tracing::info!("Waiting {delay:?} for the Discogs rate limit");
            tokio::time::sleep(delay).await;
        }

        let (nonce, timestamp) = (generate_nonce(), current_timestamp().to_string());
        let mut header: Vec<(String, String)> = [
            ("oauth_consumer_key", self.consumer_key.as_str()),
            ("oauth_nonce", &nonce),
            ("oauth_signature_method", "HMAC-SHA1"),
            ("oauth_timestamp", &timestamp),
            ("oauth_version", "1.0"),
        ]
        .iter()
        .chain(oauth)
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let signed = header.iter().chain(query).cloned().collect();
        header.push(("oauth_signature".to_string(), self.sign(&method, url, signed, token_secret)));
        let header: Vec<_> = header.iter().map(|(k, v)| format!("{k}=\"{}\"", percent_encode(v))).collect();

        let address = if query.is_empty() { url.to_string() } else { format!("{url}?{}", query_string(query)) };
        let response = self
            .http_client
            .request(method, address)
            .header("Authorization", format!("OAuth {}", header.join(", ")))
            .send()
            .await
            .context("Failed to reach Discogs")?;
        self.rate_limiter.update(&response);

        let status = response.status();
        let body = response.text().await.context("Failed to read the answer of Discogs")?;
        anyhow::ensure!(status.is_success(), "Discogs answered HTTP {status}: {body}");
        Ok(body)
    }

    /// Start OAuth 1.0a flow
    pub async fn authenticate(
        &self,
        app_handle: &tauri::AppHandle,
        callback_server: &OAuthCallbackServer,
    ) -> Result<()> {
        // Step 1: a request token
        let callback = callback_server.redirect_uri();
        let body = self
            .send(Method::POST, DISCOGS_REQUEST_TOKEN_URL, &[], &[("oauth_callback", &callback)], "")
            .await?;
        let request = token_from_form(&body)?;

        // Step 2: the user accepts in the browser
        let sign_in = callback_server.begin(&request.oauth_token);
        app_handle
            .opener()
            .open_url(format!("{DISCOGS_AUTHORIZE_URL}?oauth_token={}", request.oauth_token), None::<&str>)
            .context("Failed to open the browser")?;
        let verifier = sign_in.finish().await?;

        // Step 3: the access token
        let oauth = [("oauth_token", request.oauth_token.as_str()), ("oauth_verifier", &verifier)];
        let body = self
            .send(Method::POST, DISCOGS_ACCESS_TOKEN_URL, &[], &oauth, &request.oauth_token_secret)
            .await?;
        save_account_token(app_handle, TOKEN_KEY, &token_from_form(&body)?)
    }

    pub fn is_authenticated(&self, app_handle: &tauri::AppHandle) -> Result<bool> {
        Ok(load_account_token::<DiscogsAuthToken>(app_handle, TOKEN_KEY)?.is_some())
    }

    pub fn disconnect(&self, app_handle: &tauri::AppHandle) -> Result<()> {
        delete_account_token(app_handle, TOKEN_KEY)
    }

    /// A signed GET with the stored token.
    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(String, String)],
        app_handle: &tauri::AppHandle,
    ) -> Result<T> {
        let token: DiscogsAuthToken = load_account_token(app_handle, TOKEN_KEY)?
            .context("Not authenticated. Please connect your Discogs account first.")?;
        let url = format!("{DISCOGS_API_BASE}{path}");
        let oauth = [("oauth_token", token.oauth_token.as_str())];
        let body = self.send(Method::GET, &url, query, &oauth, &token.oauth_token_secret).await?;
        serde_json::from_str(&body).context("Failed to parse the answer of Discogs")
    }

    pub async fn search_releases(
        &self,
        query: &str,
        app_handle: &tauri::AppHandle,
    ) -> Result<DiscogsSearchResponse> {
        let params =
            [("q".to_string(), query.to_string()), ("type".to_string(), "release".to_string())];
        self.get("/database/search", &params, app_handle).await
    }

    pub async fn get_release(&self, release_id: u64, app_handle: &tauri::AppHandle) -> Result<DiscogsRelease> {
        self.get(&format!("/releases/{release_id}"), &[], app_handle).await
    }

    /// The user's lists, private ones included.
    pub async fn get_lists(&self, app_handle: &tauri::AppHandle) -> Result<Vec<DiscogsList>> {
        let identity: serde_json::Value = self.get("/oauth/identity", &[], app_handle).await?;
        let username = identity["username"]
            .as_str()
            .context("No username in the Discogs identity")?;

        // ponytail: first page only; follow `pagination.pages` if someone has over 100 lists.
        let params = [("per_page".to_string(), "100".to_string())];
        let path = format!("/users/{}/lists", percent_encode(username));
        Ok(lists_from_json(&self.get(&path, &params, app_handle).await?))
    }

    /// The releases of a list. Other items (artists, labels...) are left out.
    pub async fn get_list_releases(
        &self,
        list_id: u64,
        app_handle: &tauri::AppHandle,
    ) -> Result<Vec<DiscogsListRelease>> {
        Ok(releases_from_list_json(&self.get(&format!("/lists/{list_id}"), &[], app_handle).await?))
    }
}

/// Reads `oauth_token=...&oauth_token_secret=...`.
fn token_from_form(body: &str) -> Result<DiscogsAuthToken> {
    let mut fields: HashMap<String, String> = form_urlencoded::parse(body.as_bytes()).into_owned().collect();
    Ok(DiscogsAuthToken {
        oauth_token: fields.remove("oauth_token").context("No oauth_token in response")?,
        oauth_token_secret: fields.remove("oauth_token_secret").context("No oauth_token_secret in response")?,
    })
}

/// Percent-encode according to RFC 3986 (used by OAuth 1.0a)
fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// `a=1&b=2`, encoded.
fn query_string(params: &[(String, String)]) -> String {
    let pairs: Vec<_> =
        params.iter().map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v))).collect();
    pairs.join("&")
}

fn generate_nonce() -> String {
    let mut rng = rand::thread_rng();
    let mut bytes = [0u8; 16];
    rng.fill_bytes(&mut bytes);
    general_purpose::STANDARD.encode(bytes)
}

fn current_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn lists_from_json(data: &serde_json::Value) -> Vec<DiscogsList> {
    let lists = data["lists"].as_array().map(Vec::as_slice).unwrap_or_default();
    lists
        .iter()
        .filter_map(|list| {
            Some(DiscogsList {
                id: list["id"].as_u64()?,
                name: list["name"].as_str()?.to_string(),
            })
        })
        .collect()
}

fn releases_from_list_json(data: &serde_json::Value) -> Vec<DiscogsListRelease> {
    let items = data["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    items
        .iter()
        .filter(|item| item["type"] == "release")
        .filter_map(|item| {
            Some(DiscogsListRelease {
                id: item["id"].as_u64()?,
                title: item["display_title"].as_str()?.to_string(),
                thumb: item["image_url"]
                    .as_str()
                    .filter(|url| !url.is_empty())
                    .map(str::to_string),
            })
        })
        .collect()
}

#[cfg(test)]
mod list_tests {
    use super::*;
    use serde_json::json;

    /// The expected value comes from another implementation (Python's `hmac`).
    #[test]
    fn signs_like_oauth_1_0a_asks() {
        let client = DiscogsClient::new("key".into(), "secret".into()).unwrap();
        let params = [
            ("type", "release"),
            ("q", "Björk & co"),
            ("oauth_consumer_key", "key"),
            ("oauth_nonce", "nonce+/="),
            ("oauth_signature_method", "HMAC-SHA1"),
            ("oauth_timestamp", "1700000000"),
            ("oauth_version", "1.0"),
            ("oauth_token", "token"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()));

        let signature =
            client.sign(&Method::GET, "https://api.discogs.com/database/search", params.to_vec(), "token secret");

        assert_eq!(signature, "7AqnPa0fIdTbaWeXFEHl40qDlJM=");
    }

    #[test]
    fn waits_only_for_what_is_left_of_the_window() {
        let now = Instant::now();
        let limiter = |remaining| RateLimiter(Mutex::new(Some((remaining, now))));
        let at = |seconds| now + Duration::from_secs(seconds);

        assert_eq!(RateLimiter::default().delay(now), Duration::ZERO);
        assert_eq!(limiter(30).delay(now), Duration::ZERO);
        assert_eq!(limiter(2).delay(at(50)), Duration::from_secs(10));
        assert_eq!(limiter(2).delay(at(61)), Duration::ZERO);
    }

    #[test]
    fn a_year_discogs_writes_strangely_does_not_hide_the_results() {
        let year = |value: serde_json::Value| {
            let result: DiscogsSearchResult =
                serde_json::from_value(json!({ "id": 1, "title": "A - B", "year": value })).unwrap();
            result.year
        };
        assert_eq!(year(json!("1994")), Some(1994));
        assert_eq!(year(json!(1994)), Some(1994));
        for unknown in [json!("199?"), json!(""), json!(null), json!(-1)] {
            assert_eq!(year(unknown.clone()), None, "{unknown}");
        }
    }

    // Shapes from https://www.discogs.com/developers/#page:user-lists
    #[test]
    fn reads_the_lists_of_a_user() {
        let data = json!({
            "pagination": { "items": 1 },
            "lists": [{ "id": 1, "name": "To upload", "public": false }]
        });

        assert_eq!(lists_from_json(&data), [DiscogsList { id: 1, name: "To upload".into() }]);
    }

    #[test]
    fn keeps_only_the_releases_of_a_list() {
        let data = json!({ "items": [
            { "type": "release", "id": 4674, "display_title": "Silent Phase - The Rewired Mixes", "image_url": "https://i.discogs.com/a.jpeg" },
            { "type": "artist", "id": 3227, "display_title": "Silent Phase" },
            { "type": "release", "id": 2964, "display_title": "Various - Artificial Intelligence II", "image_url": "" }
        ]});

        let releases = releases_from_list_json(&data);

        assert_eq!(releases.iter().map(|r| r.id).collect::<Vec<_>>(), [4674, 2964]);
        assert_eq!(releases[0].thumb.as_deref(), Some("https://i.discogs.com/a.jpeg"));
        assert_eq!(releases[1].thumb, None);
    }

    #[test]
    fn an_account_without_lists_is_not_an_error() {
        assert!(lists_from_json(&json!({})).is_empty());
    }
}
