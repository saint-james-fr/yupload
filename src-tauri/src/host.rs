//! The desktop app as the host of the core.

use anyhow::{Context, Result};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_store::{Store, StoreExt};
use yupload_core::infrastructure::store::STORE_FILE;
use yupload_core::Host;

pub fn get_store(app_handle: &AppHandle) -> Result<Arc<Store<tauri::Wry>>, String> {
    app_handle.store(STORE_FILE).map_err(|e| format!("Failed to get store: {}", e))
}

pub fn save_store(store: &Store<tauri::Wry>) -> Result<(), String> {
    store.save().map_err(|e| {
        tracing::error!("Failed to save store: {}", e);
        format!("Failed to save store: {}", e)
    })
}

#[derive(Clone)]
pub struct TauriHost(pub AppHandle);

impl Host for TauriHost {
    fn resource_dir(&self) -> Option<PathBuf> {
        self.0.path().resource_dir().ok()
    }

    fn data_dir(&self) -> Result<PathBuf> {
        self.0.path().app_data_dir().context("No application data folder")
    }

    fn get(&self, key: &str) -> Result<Option<Value>> {
        Ok(get_store(&self.0).map_err(anyhow::Error::msg)?.get(key))
    }

    fn set(&self, key: &str, value: Value) -> Result<()> {
        let store = get_store(&self.0).map_err(anyhow::Error::msg)?;
        store.set(key, value);
        save_store(&store).map_err(anyhow::Error::msg)
    }

    fn delete(&self, key: &str) -> Result<()> {
        let store = get_store(&self.0).map_err(anyhow::Error::msg)?;
        store.delete(key);
        save_store(&store).map_err(anyhow::Error::msg)
    }

    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }

    fn open_url(&self, url: &str) -> Result<()> {
        Ok(self.0.opener().open_url(url, None::<&str>)?)
    }
}
