//! Batches live in the front end: a tool sends a request to the window and waits for its reply.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use yupload_core::mcp::Batches;

/// Long enough to read the tags of a hundred files and fetch a release.
const TIMEOUT: Duration = Duration::from_secs(90);

type Reply = Result<Value, String>;

#[derive(Default)]
pub struct Bridge {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
}

impl Bridge {
    fn open(&self) -> (u64, oneshot::Receiver<Reply>) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.lock().insert(id, sender);
        (id, receiver)
    }

    fn close(&self, id: u64, reply: Reply) {
        if let Some(sender) = self.lock().remove(&id) {
            let _ = sender.send(reply);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, oneshot::Sender<Reply>>> {
        self.waiting.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub async fn ask(app: &AppHandle, method: &str, params: Value) -> Reply {
    let bridge = app.state::<Bridge>();
    let (id, reply) = bridge.open();
    // After this moment nobody waits any more: the window must not start publishing.
    let deadline = chrono::Utc::now().timestamp_millis() + TIMEOUT.as_millis() as i64;
    let request = json!({ "id": id, "method": method, "params": params, "deadline": deadline });
    app.emit_to("main", "mcp-request", request).map_err(|e| e.to_string())?;
    let answer = tokio::time::timeout(TIMEOUT, reply).await;
    bridge.lock().remove(&id);
    match answer {
        Ok(Ok(reply)) => reply,
        _ => Err("The app window did not answer in time. The change may still have been made: \
                  check get_context before trying again"
            .to_string()),
    }
}

/// The batches of the window, for the tools.
pub struct WindowBatches(pub AppHandle);

impl Batches for WindowBatches {
    fn ask<'a>(&'a self, method: &'a str, params: Value) -> yupload_core::mcp::Reply<'a> {
        Box::pin(ask(&self.0, method, params))
    }

    /// Lets the window show a file the agent chose. Those the user picks are allowed by the dialog.
    fn allow_preview(&self, path: &str) {
        if let Err(e) = self.0.asset_protocol_scope().allow_file(path) {
            tracing::warn!("No preview of an agent's file: {e}");
        }
    }
}

#[tauri::command]
pub fn mcp_reply(id: u64, result: Option<Value>, error: Option<String>, bridge: tauri::State<'_, Bridge>) {
    bridge.close(id, error.map_or(Ok(result.unwrap_or(Value::Null)), Err));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_reply_reaches_the_request_it_answers() {
        let bridge = Bridge::default();
        let (first, first_reply) = bridge.open();
        let (second, second_reply) = bridge.open();

        bridge.close(second, Err("no".into()));
        bridge.close(first, Ok(json!(1)));
        bridge.close(first, Ok(json!(2)));

        assert_eq!(first_reply.await.unwrap(), Ok(json!(1)));
        assert_eq!(second_reply.await.unwrap(), Err("no".to_string()));
    }
}
