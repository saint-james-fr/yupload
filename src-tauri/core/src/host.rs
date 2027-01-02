//! What the core needs from the program that runs it: the desktop app, or later a headless server.

use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;

pub trait Host: Send + Sync {
    /// Where the files shipped with the program are: FFmpeg and the backgrounds.
    fn resource_dir(&self) -> Option<PathBuf>;
    /// Where the program keeps the user's data.
    fn data_dir(&self) -> Result<PathBuf>;
    /// A saved value.
    fn get(&self, key: &str) -> Result<Option<Value>>;
    /// Saves a value, and writes it to disk.
    fn set(&self, key: &str, value: Value) -> Result<()>;
    fn delete(&self, key: &str) -> Result<()>;
    /// Tells whoever is watching how the work goes.
    fn emit(&self, event: &str, payload: Value);
    /// Shows a page to the user, to sign in.
    fn open_url(&self, url: &str) -> Result<()>;
}
