use crate::Host;
use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Serialize};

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

pub fn delete_account_token(host: &dyn Host, key: &str) -> Result<()> {
    host.delete(key)
}
