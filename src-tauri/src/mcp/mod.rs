//! MCP server: lets an agent on this machine use the app. Off unless enabled in Settings.
//! It listens on the loopback interface only and every request needs the bearer token.

mod bridge;

pub use bridge::{mcp_reply, Bridge, __cmd__mcp_reply};

use crate::host::TauriHost;
use crate::state::{CancellationState, DiscogsClientState, YouTubeClientState};
use yupload_core::mcp::{Services, YuploadTools};

use crate::host::{get_store, save_store};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hyper::header::{AUTHORIZATION, ORIGIN};
use hyper::service::service_fn;
use hyper::StatusCode;
use hyper_util::rt::TokioIo;
use rand::RngCore;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::ServerHandler;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

pub const PORT: u16 = 47811;
pub const STORE_ENABLED: &str = "mcp_enabled";
pub const STORE_TOKEN: &str = "mcp_token";
pub const STORE_PUBLISHING: &str = "mcp_publishing";
/// What a batch started by an agent may do. The first is the default.
const PUBLISHING: [&str; 3] = ["ask", "private", "allowed"];

/// The running server, if any: what stops it, and its end.
#[derive(Default)]
pub struct McpState(Mutex<Option<(CancellationToken, tauri::async_runtime::JoinHandle<()>)>>);

#[derive(serde::Serialize)]
pub struct McpStatus {
    pub enabled: bool,
    pub running: bool,
    pub url: String,
    /// Only while enabled, to build the command shown in Settings.
    pub token: Option<String>,
    pub publishing: String,
    pub error: Option<String>,
}

fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// `None` when there is no token yet. One that cannot be read is an error: replacing it without
/// asking would lock out the agents the user configured.
fn read_token(app: &AppHandle) -> Result<Option<String>, String> {
    let Some(value) = get_store(app)?.get(STORE_TOKEN) else {
        return Ok(None);
    };
    crate::utils::decrypt_token(value.as_str().unwrap_or_default()).map(Some).map_err(|e| {
        tracing::error!("MCP token unreadable: {e:#}");
        "The access token cannot be read. Allow Yupload to use the keychain and restart it, or create a new token.".to_string()
    })
}

/// Stored like the OAuth tokens: encrypted with the key kept in the OS keychain.
fn save_token(app: &AppHandle, token: &str) -> Result<(), String> {
    let store = get_store(app)?;
    let encrypted = crate::utils::encrypt_token(token).map_err(|e| e.to_string())?;
    store.set(STORE_TOKEN, serde_json::Value::String(encrypted));
    save_store(&store)
}

fn is_enabled(app: &AppHandle) -> bool {
    get_store(app)
        .ok()
        .and_then(|store| store.get(STORE_ENABLED))
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn publishing(app: &AppHandle) -> String {
    let saved = get_store(app).ok().and_then(|store| store.get(STORE_PUBLISHING));
    let saved = saved.as_ref().and_then(|value| value.as_str());
    PUBLISHING
        .into_iter()
        .find(|known| Some(*known) == saved)
        .unwrap_or(PUBLISHING[0])
        .to_string()
}

/// Same length is not a secret; the content is compared in constant time.
fn matches_token(header: Option<&str>, token: &str) -> bool {
    let Some(given) = header.and_then(|h| h.strip_prefix("Bearer ")) else {
        return false;
    };
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}

/// Serves MCP until `stop` is cancelled. Refuses a missing or wrong token, a foreign `Origin`
/// and, through the SDK, a `Host` that is not the loopback (DNS rebinding).
async fn serve<H, F>(listener: TcpListener, token: String, handler: F, stop: CancellationToken)
where
    H: ServerHandler + Send + 'static,
    F: Fn() -> H + Send + Sync + 'static,
{
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(PORT);
    let origins = [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
    ];
    let mut config = StreamableHttpServerConfig::default().with_allowed_origins(origins.clone());
    // One request, one JSON answer: nothing to keep between calls.
    config.legacy_session_mode = false;
    config.json_response = true;
    let service = StreamableHttpService::new(
        move || Ok(handler()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let token: Arc<str> = token.into();

    loop {
        let stream = tokio::select! {
            _ = stop.cancelled() => return,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => stream,
                Err(e) => {
                    tracing::warn!("MCP connection refused: {}", e);
                    continue;
                }
            },
        };
        let (service, token, origins, stop) =
            (service.clone(), token.clone(), origins.clone(), stop.clone());
        tokio::spawn(async move {
            let handle = service_fn(move |request: hyper::Request<hyper::body::Incoming>| {
                let (service, token, origins) = (service.clone(), token.clone(), origins.clone());
                async move {
                    let header = |name| request.headers().get(name).map(|v| v.to_str().ok());
                    let refused = if header(ORIGIN)
                        .is_some_and(|o| !o.is_some_and(|o| origins.iter().any(|a| a == o)))
                    {
                        Some(StatusCode::FORBIDDEN)
                    } else if !matches_token(header(AUTHORIZATION).flatten(), &token) {
                        Some(StatusCode::UNAUTHORIZED)
                    } else {
                        None
                    };
                    let response = match refused {
                        Some(status) => {
                            let mut response = hyper::Response::new(http_body_util::combinators::BoxBody::default());
                            *response.status_mut() = status;
                            response
                        }
                        None => service.handle(request).await,
                    };
                    Ok::<_, std::convert::Infallible>(response)
                }
            });
            let connection = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), handle);
            tokio::select! {
                _ = stop.cancelled() => {}
                result = connection => {
                    if let Err(e) = result {
                        tracing::debug!("MCP connection ended: {}", e);
                    }
                }
            }
        });
    }
}

async fn stop(app: &AppHandle) {
    if let Some((cancel, ended)) = app.state::<McpState>().0.lock().await.take() {
        cancel.cancel();
        // The port is free again only once the server is gone.
        let _ = ended.await;
    }
}

async fn start(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<McpState>();
    let mut running = state.0.lock().await;
    if running.is_some() {
        return Ok(());
    }
    let token = match read_token(app)? {
        Some(token) => token,
        None => {
            let token = new_token();
            save_token(app, &token)?;
            token
        }
    };
    let listener = TcpListener::bind(("127.0.0.1", PORT))
        .await
        .map_err(|e| format!("Port {PORT} is not available: {e}"))?;
    let cancel = CancellationToken::new();
    let services = Services {
        host: Arc::new(TauriHost(app.clone())),
        youtube: app.state::<YouTubeClientState>().inner().clone(),
        discogs: app.state::<DiscogsClientState>().inner().clone(),
        cancellations: app.state::<CancellationState>().inner().clone(),
        batches: Arc::new(bridge::WindowBatches(app.clone())),
    };
    let server = tauri::async_runtime::spawn(serve(
        listener,
        token,
        move || YuploadTools::new(services.clone()),
        cancel.clone(),
    ));
    *running = Some((cancel, server));
    tracing::info!("MCP server listening on 127.0.0.1:{}", PORT);
    Ok(())
}

async fn status(app: &AppHandle, error: Option<String>) -> McpStatus {
    let enabled = is_enabled(app);
    let (token, unreadable) = match read_token(app) {
        Ok(token) => (token.filter(|_| enabled), None),
        Err(e) => (None, Some(e).filter(|_| enabled)),
    };
    McpStatus {
        enabled,
        running: app.state::<McpState>().0.lock().await.is_some(),
        url: format!("http://127.0.0.1:{PORT}/mcp"),
        token,
        publishing: publishing(app),
        error: unreadable.or(error),
    }
}

/// Starts the server at launch when the user enabled it.
pub async fn start_if_enabled(app: AppHandle) {
    if is_enabled(&app) {
        if let Err(e) = start(&app).await {
            tracing::warn!("MCP server not started: {}", e);
        }
    }
}

/// Stops the server, for "Clear all data".
pub async fn shut_down(app: &AppHandle) {
    stop(app).await;
}

#[tauri::command]
pub async fn get_mcp_status(app_handle: AppHandle) -> Result<McpStatus, String> {
    let stopped = is_enabled(&app_handle) && app_handle.state::<McpState>().0.lock().await.is_none();
    let error = stopped.then(|| format!("The server is not running. Is port {PORT} in use?"));
    Ok(status(&app_handle, error).await)
}

#[tauri::command]
pub async fn set_mcp_enabled(enabled: bool, app_handle: AppHandle) -> Result<McpStatus, String> {
    let store = get_store(&app_handle)?;
    store.set(STORE_ENABLED, serde_json::Value::Bool(enabled));
    save_store(&store)?;
    let error = if enabled {
        start(&app_handle).await.err()
    } else {
        stop(&app_handle).await;
        None
    };
    Ok(status(&app_handle, error).await)
}

/// Only the app's window can call this: no tool changes what agents are allowed to do.
#[tauri::command]
pub async fn set_mcp_publishing(publishing: String, app_handle: AppHandle) -> Result<McpStatus, String> {
    if !PUBLISHING.contains(&publishing.as_str()) {
        return Err(format!("Unknown publishing setting: {publishing}"));
    }
    let store = get_store(&app_handle)?;
    store.set(STORE_PUBLISHING, serde_json::Value::String(publishing));
    save_store(&store)?;
    Ok(status(&app_handle, None).await)
}

/// Replaces the token: agents configured with the old one lose access.
#[tauri::command]
pub async fn reset_mcp_token(app_handle: AppHandle) -> Result<McpStatus, String> {
    save_token(&app_handle, &new_token())?;
    stop(&app_handle).await;
    let error = if is_enabled(&app_handle) {
        start(&app_handle).await.err()
    } else {
        None
    };
    Ok(status(&app_handle, error).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Nothing;
    impl ServerHandler for Nothing {}

    const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;

    async fn post(port: u16, headers: &[(&str, &str)]) -> u16 {
        let mut request = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/mcp"))
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(INITIALIZE);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send().await.unwrap().status().as_u16()
    }

    #[tokio::test]
    async fn requires_the_token_and_refuses_foreign_origins_and_hosts() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = CancellationToken::new();
        tokio::spawn(serve(listener, "secret".into(), || Nothing, stop.clone()));
        let auth = ("authorization", "Bearer secret");

        assert_eq!(post(port, &[auth]).await, 200);
        assert_eq!(post(port, &[]).await, 401);
        assert_eq!(post(port, &[("authorization", "Bearer secreT")]).await, 401);
        assert_eq!(post(port, &[("authorization", "secret")]).await, 401);
        assert_eq!(post(port, &[auth, ("origin", "https://example.com")]).await, 403);
        assert_eq!(
            post(port, &[auth, ("origin", &format!("http://localhost:{port}"))]).await,
            200
        );
        assert_eq!(post(port, &[auth, ("host", "rebound.example.com")]).await, 403);
        stop.cancel();
    }

    #[test]
    fn tokens_are_long_and_different() {
        assert_ne!(new_token(), new_token());
        assert_eq!(new_token().len(), 43);
    }
}
