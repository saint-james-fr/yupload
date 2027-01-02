use crate::host::{get_store, save_store, TauriHost};
use crate::infrastructure::logging::{log_files, logs_dir};
use crate::infrastructure::store::{DISCOGS_TOKEN_KEY, YOUTUBE_TOKEN_KEY};
use crate::preferences::{self, APP_PREFERENCES_KEY, NOTIFY_ON_UPLOAD_COMPLETE_KEY, UPLOAD_HISTORY_KEY};
use crate::utils::{predefined_backgrounds, remove_app_temp_dir};

use crate::preferences::AppPreferences;

#[tauri::command]
pub async fn get_app_preferences(app_handle: tauri::AppHandle) -> Result<AppPreferences, String> {
    preferences::load(&TauriHost(app_handle))
}

#[tauri::command]
pub async fn set_app_preferences(prefs: AppPreferences, app_handle: tauri::AppHandle) -> Result<(), String> {
    tracing::debug!("Setting app preferences");
    preferences::save(&TauriHost(app_handle), &prefs)
}

#[tauri::command]
pub async fn save_upload_history(uploads: Vec<serde_json::Value>, app_handle: tauri::AppHandle) -> Result<(), String> {
    tracing::debug!("Saving upload history with {} entries", uploads.len());
    preferences::save_history(&TauriHost(app_handle), uploads)
}

#[tauri::command]
pub async fn get_upload_history(app_handle: tauri::AppHandle) -> Result<Vec<serde_json::Value>, String> {
    preferences::history(&TauriHost(app_handle))
}

/// Keys in the persistent store that should be cleared when user runs "Clear all data"
const STORE_KEYS_TO_CLEAR: &[&str] = &[
    "preferred_output_path", // legacy key (kept for backward compatibility)
    APP_PREFERENCES_KEY,
    NOTIFY_ON_UPLOAD_COMPLETE_KEY,
    UPLOAD_HISTORY_KEY,
    YOUTUBE_TOKEN_KEY,
    DISCOGS_TOKEN_KEY,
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
