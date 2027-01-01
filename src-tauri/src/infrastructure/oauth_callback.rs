//! Receives the browser at the end of a YouTube or Discogs sign-in, on a loopback port.

use crate::utils::timeout;
use anyhow::{Context, Result};
use bytes::Bytes;
use http_body_util::Full;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

/// The sign-in waiting for its browser page.
struct Waiting {
    /// What its answer must carry: YouTube's `state`, or Discogs' request token.
    expected: String,
    /// The code or verifier, or `None` when the user refused.
    sender: oneshot::Sender<Option<String>>,
}

/// One sign-in at a time, for both services.
pub struct OAuthCallbackServer {
    port: u16,
    waiting: Arc<Mutex<Option<Waiting>>>,
}

impl OAuthCallbackServer {
    /// Start the OAuth callback server (should be called once at app startup)
    pub fn start() -> Result<Self> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").context("No loopback port available")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let waiting = Arc::new(Mutex::new(None));

        let shared = waiting.clone();
        // On its own thread: the app's async runtime may not exist yet.
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            runtime.expect("Failed to create tokio runtime").block_on(accept(listener, shared));
        });
        Ok(Self { port, waiting })
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    /// Registers a sign-in. One already waiting, whose page the user closed, ends with an error.
    pub fn begin(&self, expected: &str) -> PendingSignIn {
        let (sender, receiver) = oneshot::channel();
        *lock(&self.waiting) = Some(Waiting { expected: expected.to_string(), sender });
        PendingSignIn(receiver)
    }
}

pub struct PendingSignIn(oneshot::Receiver<Option<String>>);

impl PendingSignIn {
    /// Waits for the user, and returns the code or verifier.
    pub async fn finish(self) -> Result<String> {
        tokio::time::timeout(timeout::OAUTH_VERIFICATION, self.0)
            .await
            .context("Authentication timeout - please try again")?
            .context("This sign-in was replaced by a new one")?
            .context("Authentication was cancelled or failed")
    }
}

fn lock(waiting: &Mutex<Option<Waiting>>) -> std::sync::MutexGuard<'_, Option<Waiting>> {
    waiting.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn accept(listener: std::net::TcpListener, waiting: Arc<Mutex<Option<Waiting>>>) {
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(listener) => listener,
        Err(e) => return tracing::error!("OAuth callback server not started: {e}"),
    };
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            continue;
        };
        let waiting = waiting.clone();
        // Apart, so that a browser keeping its connection open does not block the next one.
        tokio::spawn(async move {
            let service = service_fn(move |request| {
                let response = handle(&request, &waiting);
                async move { Ok::<_, std::convert::Infallible>(response) }
            });
            if let Err(e) = http1::Builder::new().serve_connection(TokioIo::new(stream), service).await {
                tracing::warn!("OAuth callback connection error: {e}");
            }
        });
    }
}

fn handle<B>(request: &Request<B>, waiting: &Mutex<Option<Waiting>>) -> Response<Full<Bytes>> {
    if request.method() != Method::GET || request.uri().path() != "/callback" {
        return respond(StatusCode::NOT_FOUND, "Not found".to_string());
    }
    let query = request.uri().query().unwrap_or_default();
    let params: HashMap<_, _> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();

    let (answer, identity) = if let Some(code) = params.get("code") {
        (Some(code.clone()), params.get("state"))
    } else if let Some(verifier) = params.get("oauth_verifier") {
        (Some(verifier.clone()), params.get("oauth_token"))
    } else if params.contains_key("error") {
        (None, params.get("state"))
    } else if let Some(token) = params.get("denied") {
        (None, Some(token))
    } else {
        return respond(StatusCode::BAD_REQUEST, "Missing code or error parameter".to_string());
    };

    // Only the sign-in this app started may deliver a code, or report its failure. The standard has
    // Discogs repeat the request token, but its documentation only promises the verifier.
    let unnamed_verifier = params.contains_key("oauth_verifier") && identity.is_none();
    let Some(sign_in) =
        lock(waiting).take_if(|w| unnamed_verifier || identity == Some(&w.expected))
    else {
        return respond(StatusCode::BAD_REQUEST, "Unexpected sign-in response".to_string());
    };
    let page = match answer {
        // Cautious: the app still has to exchange the code.
        Some(_) => page("Almost done", "Yupload is finishing the sign-in. You can close this page."),
        None => page("Sign-in cancelled", "Yupload was not connected. You can close this page."),
    };
    let _ = sign_in.sender.send(answer);
    respond(StatusCode::OK, page)
}

fn respond(status: StatusCode, body: String) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body)));
    *response.status_mut() = status;
    let html = hyper::header::HeaderValue::from_static("text/html; charset=utf-8");
    response.headers_mut().insert(hyper::header::CONTENT_TYPE, html);
    response
}

/// Brings the app back to the front through its link; browsers may ask first.
fn page(title: &str, text: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{title} - Yupload</title>
<style>
  body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; text-align: center;
         font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
         background: hsl(0 0% 8%); color: hsl(0 0% 95%); }}
  main {{ padding: 2rem; max-width: 28rem; }}
  h1 {{ font-size: 1.5rem; }}
  p {{ line-height: 1.5; color: hsl(0 0% 72%); }}
  a {{ color: hsl(40 90% 58%); }}
</style>
</head>
<body>
<main>
  <h1>{title}</h1>
  <p>{text}</p>
  <p><a href="yupload://">Back to Yupload</a></p>
</main>
<script>location.href = "yupload://";</script>
</body>
</html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn call(server: &OAuthCallbackServer, query: &str) -> u16 {
        reqwest::get(format!("{}?{query}", server.redirect_uri())).await.unwrap().status().as_u16()
    }

    #[tokio::test]
    async fn the_callback_accepts_only_the_sign_in_it_started() {
        let server = OAuthCallbackServer::start().unwrap();
        // No sign-in in progress.
        assert_eq!(call(&server, "code=forged&state=anything").await, 400);

        let sign_in = server.begin("s3cret");
        assert_eq!(call(&server, "code=forged").await, 400);
        assert_eq!(call(&server, "code=forged&state=guess").await, 400);
        assert_eq!(call(&server, "error=access_denied&state=guess").await, 400);

        assert_eq!(call(&server, "code=real&state=s3cret").await, 200);
        assert_eq!(sign_in.finish().await.unwrap(), "real");
        // The same answer does not count twice.
        assert_eq!(call(&server, "code=real&state=s3cret").await, 400);
    }

    /// The first one used to hold the client until its five minutes were over.
    #[tokio::test]
    async fn starting_again_ends_the_sign_in_whose_page_was_closed() {
        let server = OAuthCallbackServer::start().unwrap();
        let first = server.begin("first");
        let second = server.begin("second");

        assert!(first.finish().await.unwrap_err().to_string().contains("replaced"));
        assert_eq!(call(&server, "oauth_verifier=v&oauth_token=second").await, 200);
        assert_eq!(second.finish().await.unwrap(), "v");
    }

    #[tokio::test]
    async fn refusing_on_either_site_ends_the_wait() {
        let server = OAuthCallbackServer::start().unwrap();
        for refusal in ["error=access_denied&state=it", "denied=it"] {
            let sign_in = server.begin("it");
            assert_eq!(call(&server, refusal).await, 200);
            assert!(sign_in.finish().await.unwrap_err().to_string().contains("cancelled"), "{refusal}");
        }
    }
}
