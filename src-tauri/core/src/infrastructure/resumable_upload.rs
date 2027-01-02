//! YouTube's resumable upload protocol: the file is read and sent one chunk at a
//! time, and an interrupted chunk restarts from what the server confirms it has.
//! <https://developers.google.com/youtube/v3/guides/using_resumable_upload_protocol>

use super::youtube_client::refusal;
use crate::domain::youtube_models::ConnectionExpired;
use crate::utils::retry;
use anyhow::{bail, Context, Result};
use reqwest::{header, Client, Response, StatusCode};
use std::future::Future;
use std::io::SeekFrom;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::sync::CancellationToken;

/// YouTube wants a multiple of 256 KiB for every chunk but the last.
pub const CHUNK_SIZE: u64 = 8 * 1024 * 1024;

/// Failures in a row before giving up. The wait doubles after each one.
const MAX_FAILURES: u32 = 5;

/// Sends `file` to an upload session and returns the server's final answer.
///
/// Cancelling stops the transfer, except for a last chunk already on its way:
/// the server may publish the video then, and the caller must learn its id.
pub async fn send_file<T>(
    client: &Client,
    session_url: &str,
    file: &mut File,
    chunk_size: u64,
    mut access_token: impl FnMut() -> T,
    cancel: &CancellationToken,
    on_progress: impl Fn(u64, u64),
) -> Result<Response>
where
    T: Future<Output = Result<String>>,
{
    let total = file.metadata().await?.len();
    let mut offset = 0;
    let mut failures = 0;
    // After a failure, ask the server how far it got before sending more.
    let mut resync = false;

    loop {
        let end = total.min(offset + chunk_size);
        let last = end == total;
        let token = match access_token().await {
            Ok(token) => token,
            Err(error) if error.is::<ConnectionExpired>() => return Err(error),
            // Google was unreachable for a moment: the same wait as for a chunk.
            Err(_) if cancel.is_cancelled() && !resync => bail!("Cancelled"),
            Err(error) => {
                wait_after_failure(&mut failures, &format!("{error:#}"), cancel).await?;
                continue;
            }
        };
        let request = client.put(session_url).bearer_auth(token);
        let request = if resync {
            request
                .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                .header(header::CONTENT_LENGTH, 0)
        } else {
            if cancel.is_cancelled() {
                bail!("Cancelled");
            }
            let mut chunk = vec![0; (end - offset) as usize];
            file.seek(SeekFrom::Start(offset)).await?;
            file.read_exact(&mut chunk)
                .await
                .context("The video file changed while it was being uploaded")?;
            request
                .header(header::CONTENT_TYPE, "video/*")
                .header(header::CONTENT_RANGE, format!("bytes {offset}-{}/{total}", end - 1))
                .body(chunk)
        };

        let sent = if last {
            request.send().await
        } else {
            tokio::select! {
                _ = cancel.cancelled() => bail!("Cancelled"),
                sent = request.send() => sent,
            }
        };

        let failure = match sent {
            Ok(response) if response.status().is_success() => return Ok(response),
            // 308 "Resume Incomplete": the `Range` header says what the server has.
            Ok(response) if response.status() == StatusCode::PERMANENT_REDIRECT => {
                let received = received_bytes(&response);
                let stuck = !resync && received <= offset;
                resync = false;
                if received > offset {
                    failures = 0;
                    on_progress(received, total);
                }
                offset = received;
                if !stuck {
                    continue;
                }
                "the server did not accept the data".to_string()
            }
            Ok(response) if response.status().is_server_error() => {
                format!("HTTP {}", response.status())
            }
            Ok(response) => {
                let status = response.status();
                bail!("HTTP {status}: {}", refusal(&response.text().await.unwrap_or_default()));
            }
            Err(error) => error.to_string(),
        };

        wait_after_failure(&mut failures, &failure, cancel).await?;
        resync = true;
    }
}

/// Waits before a new attempt, or gives up after too many.
async fn wait_after_failure(failures: &mut u32, failure: &str, cancel: &CancellationToken) -> Result<()> {
    *failures += 1;
    if *failures > MAX_FAILURES {
        bail!("Upload interrupted: {failure}");
    }
    tracing::warn!("Upload interrupted, retrying: {failure}");
    // A cancellation ends the wait, not the attempt: the last chunk may have arrived, and then the
    // next answer holds the id of a published video.
    let delay = retry::YOUTUBE_RETRY_DELAY * 2u32.pow(*failures - 1);
    let _ = tokio::time::timeout(delay, cancel.cancelled()).await;
    Ok(())
}

/// `Range: bytes=0-41` means 42 bytes received. No header means none.
fn received_bytes(response: &Response) -> u64 {
    response
        .headers()
        .get(header::RANGE)
        .and_then(|range| range.to_str().ok())
        .and_then(|range| range.rsplit('-').next())
        .and_then(|last| last.parse::<u64>().ok())
        .map_or(0, |last| last + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::server::conn::http1;
    use hyper::service::service_fn;
    use hyper_util::rt::TokioIo;
    use std::sync::{Arc, Mutex};

    const CONTENT: &[u8] = b"0123456789";

    #[derive(Default)]
    struct Server {
        received: Vec<u8>,
        /// `Content-Range` of every request, in order.
        ranges: Vec<String>,
        /// Request that keeps half of its chunk and answers this status.
        fail: Option<(usize, u16)>,
        /// Request during which the user cancels.
        cancel: Option<(usize, CancellationToken)>,
    }

    /// Fake upload session. Returns its address.
    async fn serve(server: Arc<Mutex<Server>>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let server = server.clone();
                let service = service_fn(move |request: hyper::Request<hyper::body::Incoming>| {
                    let server = server.clone();
                    async move { Ok::<_, hyper::Error>(answer(&server, request).await) }
                });
                tokio::spawn(http1::Builder::new().serve_connection(TokioIo::new(stream), service));
            }
        });
        url
    }

    async fn answer(
        server: &Mutex<Server>,
        request: hyper::Request<hyper::body::Incoming>,
    ) -> hyper::Response<Full<Bytes>> {
        let range = request.headers()["content-range"].to_str().unwrap().to_string();
        let body = request.into_body().collect().await.unwrap().to_bytes();
        let (status, received, cancel) = {
            let mut server = server.lock().unwrap();
            let number = server.ranges.len();
            server.ranges.push(range);
            let failing = server.fail.filter(|(n, _)| *n == number);
            let kept = if failing.is_some() { body.len() / 2 } else { body.len() };
            server.received.extend_from_slice(&body[..kept]);
            let cancel = server.cancel.clone().filter(|(n, _)| *n == number);
            (failing.map(|(_, status)| status), server.received.len(), cancel)
        };
        if let Some((_, token)) = cancel {
            token.cancel();
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }

        let response = hyper::Response::builder();
        let (response, body) = match status {
            Some(status) => (response.status(status), "refused"),
            None if received == CONTENT.len() => (response.status(200), r#"{"id":"vid"}"#),
            None if received > 0 => (
                response
                    .status(308)
                    .header("Range", format!("bytes=0-{}", received - 1)),
                "",
            ),
            None => (response.status(308), ""),
        };
        response.body(Full::new(Bytes::from(body))).unwrap()
    }

    /// Uploads `CONTENT` in chunks of 4 bytes. Returns the outcome and the progress reports.
    async fn upload(
        server: &Arc<Mutex<Server>>,
        cancel: &CancellationToken,
        on_progress: impl Fn(u64),
    ) -> (Result<String>, Vec<u64>) {
        upload_with_tokens(server, cancel, on_progress, |_| Ok("token".to_string())).await
    }

    /// `token` answers the nth request for an access token.
    async fn upload_with_tokens(
        server: &Arc<Mutex<Server>>,
        cancel: &CancellationToken,
        on_progress: impl Fn(u64),
        token: impl Fn(usize) -> Result<String>,
    ) -> (Result<String>, Vec<u64>) {
        let asked = std::cell::Cell::new(0);
        let url = serve(server.clone()).await;
        // Named after the server's port: tests run in parallel.
        let name = format!("yupload-upload-test-{}", url.rsplit(':').next().unwrap());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, CONTENT).unwrap();
        let progress = Mutex::new(Vec::new());

        let sent = send_file(
            &Client::new(),
            &url,
            &mut File::open(&path).await.unwrap(),
            4,
            || {
                let answer = token(asked.replace(asked.get() + 1));
                async move { answer }
            },
            cancel,
            |received, total| {
                assert_eq!(total, 10);
                progress.lock().unwrap().push(received);
                on_progress(received);
            },
        )
        .await;
        std::fs::remove_file(&path).unwrap();
        let outcome = match sent {
            Ok(response) => Ok(response.text().await.unwrap()),
            Err(error) => Err(error),
        };
        (outcome, progress.into_inner().unwrap())
    }

    #[tokio::test]
    async fn sends_the_file_in_chunks_and_reports_progress() {
        let server = Arc::new(Mutex::new(Server::default()));

        let (outcome, progress) = upload(&server, &CancellationToken::new(), |_| {}).await;

        assert_eq!(outcome.unwrap(), r#"{"id":"vid"}"#);
        assert_eq!(progress, [4, 8]);
        let server = server.lock().unwrap();
        assert_eq!(server.ranges, ["bytes 0-3/10", "bytes 4-7/10", "bytes 8-9/10"]);
        assert_eq!(server.received, CONTENT);
    }

    #[tokio::test]
    async fn resumes_from_what_the_server_received() {
        let server = Arc::new(Mutex::new(Server {
            fail: Some((1, 503)),
            ..Default::default()
        }));

        let (outcome, _) = upload(&server, &CancellationToken::new(), |_| {}).await;

        assert!(outcome.is_ok());
        let server = server.lock().unwrap();
        assert_eq!(
            server.ranges,
            ["bytes 0-3/10", "bytes 4-7/10", "bytes */10", "bytes 6-9/10"]
        );
        assert_eq!(server.received, CONTENT);
    }

    #[tokio::test]
    async fn a_token_that_cannot_be_refreshed_for_a_moment_does_not_end_the_upload() {
        let server = Arc::new(Mutex::new(Server::default()));
        let token = |n| if n == 1 { Err(anyhow::anyhow!("no network")) } else { Ok("token".to_string()) };

        let (outcome, _) = upload_with_tokens(&server, &CancellationToken::new(), |_| {}, token).await;

        assert!(outcome.is_ok());
        assert_eq!(server.lock().unwrap().received, CONTENT);
    }

    #[tokio::test]
    async fn a_connection_that_ended_stops_the_upload_at_once() {
        let server = Arc::new(Mutex::new(Server::default()));
        let token = |_| Err(ConnectionExpired("reconnect".to_string()).into());

        let (outcome, _) = upload_with_tokens(&server, &CancellationToken::new(), |_| {}, token).await;

        assert_eq!(outcome.unwrap_err().to_string(), "reconnect");
        assert!(server.lock().unwrap().ranges.is_empty());
    }

    #[tokio::test]
    async fn a_refused_upload_is_not_retried() {
        let server = Arc::new(Mutex::new(Server {
            fail: Some((0, 403)),
            ..Default::default()
        }));

        let (outcome, _) = upload(&server, &CancellationToken::new(), |_| {}).await;

        assert!(outcome.unwrap_err().to_string().contains("HTTP 403"));
        assert_eq!(server.lock().unwrap().ranges.len(), 1);
    }

    #[tokio::test]
    async fn cancel_abandons_the_chunk_in_flight_and_sends_no_more() {
        let cancel = CancellationToken::new();
        let server = Arc::new(Mutex::new(Server {
            cancel: Some((1, cancel.clone())),
            ..Default::default()
        }));

        let (outcome, progress) = upload(&server, &cancel, |_| {}).await;

        assert_eq!(outcome.unwrap_err().to_string(), "Cancelled");
        assert_eq!(progress, [4]);
        assert_eq!(server.lock().unwrap().ranges.len(), 2);
    }

    #[tokio::test]
    async fn cancel_during_the_last_chunk_still_returns_the_published_video() {
        let cancel = CancellationToken::new();
        let server = Arc::new(Mutex::new(Server {
            cancel: Some((2, cancel.clone())),
            ..Default::default()
        }));

        let (outcome, _) = upload(&server, &cancel, |_| {}).await;

        assert_eq!(outcome.unwrap(), r#"{"id":"vid"}"#);
    }
}
