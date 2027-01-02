use crate::host::{get_store, save_store, TauriHost};
use crate::infrastructure::logging::{log_files, logs_dir};
use crate::utils::{predefined_backgrounds, remove_app_temp_dir};
use serde::{Deserialize, Serialize};

/// Key under which the full preferences blob is stored in the plugin store.
const APP_PREFERENCES_KEY: &str = "app_preferences";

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

fn load_app_preferences(app_handle: &tauri::AppHandle) -> Result<AppPreferences, String> {
    let store = get_store(app_handle)?;

    // Try new structured preferences blob first
    let mut prefs = if let Some(value) = store.get(APP_PREFERENCES_KEY) {
        serde_json::from_value::<AppPreferences>(value.clone())
            .map_err(|e| format!("Failed to parse app preferences: {}", e))?
    } else {
        AppPreferences::default()
    };

    // Backwards compatibility: migrate legacy notify_on_upload_complete key.
    if prefs.notify_on_upload_complete.is_none() {
        if let Some(legacy) = store.get(NOTIFY_ON_UPLOAD_COMPLETE_KEY) {
            if let Ok(enabled) = serde_json::from_value::<bool>(legacy.clone()) {
                prefs.notify_on_upload_complete = Some(enabled);
            }
        }
    }

    Ok(prefs)
}

fn save_app_preferences(app_handle: &tauri::AppHandle, prefs: &AppPreferences) -> Result<(), String> {
    let store = get_store(app_handle)?;
    let value = serde_json::to_value(prefs)
        .map_err(|e| {
            tracing::error!("Failed to serialize app preferences: {}", e);
            format!("Failed to serialize app preferences: {}", e)
        })?;
    store.set(APP_PREFERENCES_KEY.to_string(), value);
    save_store(&store)?;
    tracing::debug!("App preferences saved successfully");
    Ok(())
}

#[tauri::command]
pub async fn get_app_preferences(app_handle: tauri::AppHandle) -> Result<AppPreferences, String> {
    load_app_preferences(&app_handle)
}

#[tauri::command]
pub async fn set_app_preferences(
    prefs: AppPreferences,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    tracing::debug!("Setting app preferences");
    save_app_preferences(&app_handle, &prefs)
}

const NOTIFY_ON_UPLOAD_COMPLETE_KEY: &str = "notify_on_upload_complete";

#[tauri::command]
pub async fn save_upload_history(
    uploads: Vec<serde_json::Value>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    tracing::debug!("Saving upload history with {} entries", uploads.len());
    
    let store = get_store(&app_handle)?;

    let uploads_value = serde_json::to_value(&uploads)
        .map_err(|e| {
            tracing::error!("Failed to serialize upload history: {}", e);
            format!("Failed to serialize uploads: {}", e)
        })?;
    store.set("upload_history".to_string(), uploads_value);

    save_store(&store)?;

    tracing::info!("Upload history saved successfully with {} entries", uploads.len());
    Ok(())
}

#[tauri::command]
pub async fn get_upload_history(
    app_handle: tauri::AppHandle,
) -> Result<Vec<serde_json::Value>, String> {
    let store = get_store(&app_handle)?;

    if let Some(value) = store.get("upload_history") {
        let uploads: Vec<serde_json::Value> = serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to parse upload history: {}", e))?;
        Ok(uploads)
    } else {
        Ok(Vec::new())
    }
}

/// Keys in the persistent store that should be cleared when user runs "Clear all data"
const STORE_KEYS_TO_CLEAR: &[&str] = &[
    "preferred_output_path", // legacy key (kept for backward compatibility)
    APP_PREFERENCES_KEY,
    NOTIFY_ON_UPLOAD_COMPLETE_KEY,
    "upload_history",
    "youtube_token",
    "discogs_token",
    crate::mcp::STORE_ENABLED,
    crate::mcp::STORE_TOKEN,
    crate::mcp::STORE_PUBLISHING,
];

#[tauri::command]
pub async fn clear_all_data(app_handle: tauri::AppHandle) -> Result<(), String> {
    let store = get_store(&app_handle)?;
    for key in STORE_KEYS_TO_CLEAR {
        store.delete(key);
    }
    save_store(&store)?;
    crate::mcp::shut_down(&app_handle).await;
    remove_app_temp_dir();

    let backgrounds = predefined_backgrounds::user_dir(&TauriHost(app_handle.clone()))?;
    if let Err(e) = std::fs::remove_dir_all(&backgrounds) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("Failed to delete the imported backgrounds: {e}"));
        }
    }
    // Today's log is still being written: emptied, where the others are deleted.
    let logs = logs_dir(&TauriHost(app_handle.clone())).map_err(|e| e.to_string())?;
    for file in log_files(&logs) {
        if std::fs::remove_file(&file).is_err() {
            let _ = std::fs::write(&file, "");
        }
    }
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
