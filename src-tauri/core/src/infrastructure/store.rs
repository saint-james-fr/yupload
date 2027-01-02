use crate::utils::file_ops::write_private;
use crate::Host;
use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;

pub const STORE_FILE: &str = "yupload.store";
pub const YOUTUBE_TOKEN_KEY: &str = "youtube_token";
pub const DISCOGS_TOKEN_KEY: &str = "discogs_token";

/// `yupload.store` without Tauri: the JSON object the desktop app's store plugin writes.
///
/// ponytail: the file is read at each call and one process writes at a time. The desktop app
/// keeps its own copy in memory: running both on one account needs a lock on the file.
pub struct FileStore {
    path: PathBuf,
    writing: Mutex<()>,
}

impl FileStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self { path: data_dir.into().join(STORE_FILE), writing: Mutex::new(()) }
    }

    /// A file that cannot be read is an error: it must never be written over.
    fn read(&self) -> Result<Map<String, Value>> {
        match std::fs::read(&self.path) {
            Ok(content) => serde_json::from_slice(&content).context("The store file is damaged"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
            Err(e) => Err(e).context("Failed to read the store file"),
        }
    }

    fn change(&self, change: impl FnOnce(&mut Map<String, Value>)) -> Result<()> {
        let _writing = self.writing.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut values = self.read()?;
        change(&mut values);
        write_private(&self.path, &serde_json::to_vec_pretty(&values)?, true).context("Failed to save the store file")
    }

    pub fn get(&self, key: &str) -> Result<Option<Value>> {
        Ok(self.read()?.remove(key))
    }

    pub fn set(&self, key: &str, value: Value) -> Result<()> {
        self.change(|values| {
            values.insert(key.to_string(), value);
        })
    }

    pub fn delete(&self, key: &str) -> Result<()> {
        self.change(|values| {
            values.remove(key);
        })
    }
}

/// Reads an account's token, stored encrypted or, by very old versions, as plain JSON.
pub fn load_account_token<T: DeserializeOwned>(host: &dyn Host, key: &str) -> Result<Option<T>> {
    let Some(value) = host.get(key)? else { return Ok(None) };
    let token = match value.as_str() {
        Some(encrypted) => serde_json::from_str(&crate::utils::decrypt_token(encrypted)?),
        None => serde_json::from_value(value),
    };
    token.map(Some).context("Failed to parse the stored token")
}

pub fn save_account_token<T: Serialize>(host: &dyn Host, key: &str, token: &T) -> Result<()> {
    let encrypted = crate::utils::encrypt_token(&serde_json::to_string(token)?)?;
    host.set(key, serde_json::Value::String(encrypted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder() -> PathBuf {
        std::env::temp_dir().join(format!("yupload-store-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn keeps_what_the_desktop_app_saved() {
        let dir = folder();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("yupload.store"), r#"{ "upload_history": [1], "youtube_token": "t" }"#).unwrap();
        let store = FileStore::new(&dir);

        store.set("mcp_publishing", json!("private")).unwrap();
        store.delete("youtube_token").unwrap();

        assert_eq!(store.get("upload_history").unwrap(), Some(json!([1])));
        assert_eq!(store.get("mcp_publishing").unwrap(), Some(json!("private")));
        assert_eq!(store.get("youtube_token").unwrap(), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_damaged_file_is_never_written_over() {
        let dir = folder();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("yupload.store"), "{ not json").unwrap();
        let store = FileStore::new(&dir);

        assert!(store.get("a").is_err());
        assert!(store.set("a", json!(1)).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("yupload.store")).unwrap(), "{ not json");
        std::fs::remove_dir_all(dir).ok();
    }
}
