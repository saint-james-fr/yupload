use crate::host::TauriHost;
use crate::infrastructure::audio_metadata::AudioMetadata;
use crate::state::CancellationState;
use crate::use_cases::jobs;
use crate::utils::validate_user_path_str;
use std::sync::Arc;

#[tauri::command]
pub async fn normalize_audio_files_standalone(
    audio_paths: Vec<String>,
    output_path: String,
    high_pass_filter: Option<bool>,
    add_suffix: Option<bool>,
    app_handle: tauri::AppHandle,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<serde_json::Value, String> {
    let host = Arc::new(TauriHost(app_handle));
    jobs::normalize_audio(audio_paths, output_path, high_pass_filter, add_suffix, host, &cancellation_state).await
}

#[tauri::command]
pub async fn get_audio_metadata(audio_path: String) -> Result<AudioMetadata, String> {
    validate_user_path_str(&audio_path)?;
    tokio::task::spawn_blocking(move || AudioMetadata::from_file(&audio_path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
