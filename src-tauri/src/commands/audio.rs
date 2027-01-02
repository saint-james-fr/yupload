use crate::commands::cancel::OP_TYPE_AUDIO_NORMALIZATION;
use crate::host::TauriHost;
use crate::infrastructure::audio_metadata::AudioMetadata;
use crate::infrastructure::audio_normalizer::normalize_audio_files_to_directory;
use crate::state::CancellationState;
use crate::utils::{calculate_optimal_concurrency, file, validate_user_path_str};
use std::sync::Arc;
use tauri::Emitter;

#[tauri::command]
pub async fn normalize_audio_files_standalone(
    audio_paths: Vec<String>,
    output_path: String,
    high_pass_filter: Option<bool>,
    add_suffix: Option<bool>,
    app_handle: tauri::AppHandle,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<serde_json::Value, String> {
    if audio_paths.len() > file::MAX_FILES_PER_OPERATION {
        return Err(format!(
            "Cannot normalize more than {} audio files at once. Please select fewer files.",
            file::MAX_FILES_PER_OPERATION
        ));
    }
    for path in &audio_paths {
        validate_user_path_str(path)?;
    }
    validate_user_path_str(&output_path)?;

    let (cancel, _) = cancellation_state.lock().await.begin(OP_TYPE_AUDIO_NORMALIZATION, 0)?;
    let total = audio_paths.len();
    let _ = app_handle.emit(
        "audio-normalization-start",
        serde_json::json!({
            "total": total,
            "message": format!("Starting normalization of {total} audio file(s)...")
        }),
    );

    let (max_jobs, _) = calculate_optimal_concurrency(total, Some(4));
    let result = normalize_audio_files_to_directory(
        audio_paths,
        &output_path,
        max_jobs,
        high_pass_filter.unwrap_or(false),
        add_suffix.unwrap_or(true),
        Some(Arc::new(TauriHost(app_handle.clone()))),
        Some(cancel),
    )
    .await;
    cancellation_state.lock().await.end(OP_TYPE_AUDIO_NORMALIZATION);
    let (successful, failed) = result.map_err(|e| format!("Failed to normalize audio files: {e:#}"))?;

    let _ = app_handle.emit(
        "audio-normalization-complete",
        serde_json::json!({
            "total": total,
            "message": format!("Successfully normalized {} audio file(s)", successful.len())
        }),
    );
    Ok(serde_json::json!({ "successful": successful, "failed": failed }))
}

#[tauri::command]
pub async fn get_audio_metadata(audio_path: String) -> Result<AudioMetadata, String> {
    validate_user_path_str(&audio_path)?;
    tokio::task::spawn_blocking(move || AudioMetadata::from_file(&audio_path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
