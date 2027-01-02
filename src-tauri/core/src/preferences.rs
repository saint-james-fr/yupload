//! Preferences and upload history, as the store keeps them.

use crate::Host;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Key under which the full preferences blob is stored.
pub const APP_PREFERENCES_KEY: &str = "app_preferences";
pub const NOTIFY_ON_UPLOAD_COMPLETE_KEY: &str = "notify_on_upload_complete";
pub const UPLOAD_HISTORY_KEY: &str = "upload_history";

/// Description template block for upload descriptions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DescriptionTemplateBlock {
    pub id: String,
    /// "tag" or "text"
    #[serde(rename = "type")]
    pub kind: String,
    pub enabled: bool,
    #[serde(rename = "tagKey", alias = "tag_key")]
    pub tag_key: Option<String>,
    pub content: Option<String>,
}

/// Structured application preferences persisted in the store.
///
/// All fields are optional so we can evolve this over time without breaking
/// existing data; the frontend applies sensible defaults when a field is `None`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppPreferences {
    /// Enhanced output paths - separate for audio and video
    pub preferred_audio_output_path: Option<String>,
    pub preferred_video_output_path: Option<String>,

    /// Predefined input paths for file selection
    pub preferred_audio_input_path: Option<String>,
    pub preferred_image_input_path: Option<String>,

    // Creation defaults
    pub default_normalize_for_creation: Option<bool>,
    pub default_high_pass_when_normalizing: Option<bool>,
    pub default_image_style: Option<String>,
    pub default_fit_mode: Option<String>,
    pub default_background_predefined_id: Option<String>,

    // Upload defaults
    pub default_privacy_status: Option<String>,
    pub default_category_id: Option<String>,
    pub default_playlist_id: Option<String>,

    /// Notify via desktop notification when uploads complete.
    pub notify_on_upload_complete: Option<bool>,

    /// Standalone audio normalization output behaviour.
    /// When true or None: add "-normalized" suffix to filenames (recommended).
    /// When false: keep the original names. An existing file is never overwritten.
    pub normalize_audio_add_suffix: Option<bool>,

    // Last-used paths per flow
    pub last_audio_source: Option<String>,
    pub last_image_source: Option<String>,
    pub last_video_output: Option<String>,
    pub last_normalize_output: Option<String>,
    pub last_audio_export_output: Option<String>,
    pub last_upload_source: Option<String>,

    // Description template
    pub description_template_blocks: Option<Vec<DescriptionTemplateBlock>>,

    /// What the user wants an agent to know that no setting can say.
    pub agent_instructions: Option<String>,

    // Unified upload defaults
    pub default_save_videos_locally: Option<bool>,
}

pub fn load(host: &dyn Host) -> Result<AppPreferences, String> {
    let get = |key| host.get(key).map_err(|e| format!("{e:#}"));

    // Try new structured preferences blob first
    let mut prefs = match get(APP_PREFERENCES_KEY)? {
        Some(value) => serde_json::from_value::<AppPreferences>(value)
            .map_err(|e| format!("Failed to parse app preferences: {}", e))?,
        None => AppPreferences::default(),
    };

    // Backwards compatibility: migrate legacy notify_on_upload_complete key.
    if prefs.notify_on_upload_complete.is_none() {
        prefs.notify_on_upload_complete = get(NOTIFY_ON_UPLOAD_COMPLETE_KEY)?.and_then(|v| v.as_bool());
    }

    Ok(prefs)
}

pub fn save(host: &dyn Host, prefs: &AppPreferences) -> Result<(), String> {
    let value = serde_json::to_value(prefs).map_err(|e| format!("Failed to serialize app preferences: {}", e))?;
    host.set(APP_PREFERENCES_KEY, value).map_err(|e| format!("{e:#}"))?;
    tracing::debug!("App preferences saved successfully");
    Ok(())
}

pub fn history(host: &dyn Host) -> Result<Vec<Value>, String> {
    match host.get(UPLOAD_HISTORY_KEY).map_err(|e| format!("{e:#}"))? {
        Some(value) => serde_json::from_value(value).map_err(|e| format!("Failed to parse upload history: {}", e)),
        None => Ok(Vec::new()),
    }
}

pub fn save_history(host: &dyn Host, uploads: Vec<Value>) -> Result<(), String> {
    let count = uploads.len();
    host.set(UPLOAD_HISTORY_KEY, Value::Array(uploads)).map_err(|e| format!("{e:#}"))?;
    tracing::info!("Upload history saved successfully with {count} entries");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::AppPreferences;

    /// Serde drops unknown fields, so a key missing from the struct is lost on the next save.
    #[test]
    fn every_frontend_preference_key_is_persisted() {
        let ts = include_str!("../../../src/composables/usePreferences.ts");
        let body = ts
            .split_once("export type AppPreferences = {")
            .and_then(|(_, rest)| rest.split_once("\n};"))
            .expect("AppPreferences type not found")
            .0;
        let keys: Vec<&str> = body
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//"))
            .filter_map(|line| line.split_once("?:").map(|(key, _)| key))
            .collect();
        assert!(keys.len() > 10, "parsed only {keys:?}");

        let saved = serde_json::to_value(AppPreferences::default()).unwrap();
        let missing: Vec<&&str> = keys.iter().filter(|key| saved.get(**key).is_none()).collect();
        assert!(missing.is_empty(), "keys lost on save: {missing:?}");
    }
}
