use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::sync::Arc;
use tauri::AppHandle;
use tauri_plugin_store::{Store, StoreExt};

const STORE_PATH: &str = "yupload.store";

/// Get the store instance
pub fn get_store(app_handle: &AppHandle) -> Result<Arc<Store<tauri::Wry>>, String> {
    app_handle.store(STORE_PATH).map_err(|e| format!("Failed to get store: {}", e))
}

/// Save store changes
pub fn save_store(store: &Store<tauri::Wry>) -> Result<(), String> {
    store.save().map_err(|e| {
        tracing::error!("Failed to save store: {}", e);
        format!("Failed to save store: {}", e)
    })
}

/// Reads an account's token, stored encrypted or, by very old versions, as plain JSON.
pub fn load_account_token<T: DeserializeOwned>(app_handle: &AppHandle, key: &str) -> Result<Option<T>> {
    let store = get_store(app_handle).map_err(anyhow::Error::msg)?;
    let Some(value) = store.get(key) else { return Ok(None) };
    let token = match value.as_str() {
        Some(encrypted) => serde_json::from_str(&crate::utils::decrypt_token(encrypted)?),
        None => serde_json::from_value(value),
    };
    token.map(Some).context("Failed to parse the stored token")
}

pub fn save_account_token<T: Serialize>(app_handle: &AppHandle, key: &str, token: &T) -> Result<()> {
    let encrypted = crate::utils::encrypt_token(&serde_json::to_string(token)?)?;
    let store = get_store(app_handle).map_err(anyhow::Error::msg)?;
    store.set(key, serde_json::Value::String(encrypted));
    save_store(&store).map_err(anyhow::Error::msg)
}

pub fn delete_account_token(app_handle: &AppHandle, key: &str) -> Result<()> {
    let store = get_store(app_handle).map_err(anyhow::Error::msg)?;
    store.delete(key);
    save_store(&store).map_err(anyhow::Error::msg)
}
