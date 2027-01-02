//! Whole operations, as the window and agents ask for them: limits, checks, cancellation.

use crate::domain::{BulkVideoRequest, BulkVideoResult};
use crate::infrastructure::audio_normalizer::normalize_audio_files_to_directory;
use crate::state::CancellationState;
use crate::utils::cancellations::{OP_TYPE_AUDIO_NORMALIZATION, OP_TYPE_BULK_VIDEO_CREATION};
use crate::utils::{calculate_optimal_concurrency, file, validate_user_path_str, Job};
use crate::Host;
use std::sync::Arc;

pub async fn create_videos(
    request: BulkVideoRequest,
    host: Arc<dyn Host>,
    cancellations: &CancellationState,
) -> Result<BulkVideoResult, String> {
    let count = request.audio_paths.len();
    if count > file::MAX_FILES_PER_OPERATION {
        return Err(format!(
            "Cannot create more than {} videos at once. Please select fewer audio files.",
            file::MAX_FILES_PER_OPERATION
        ));
    }
    // The paths of each video are checked on its turn: a bad one must not stop the others.
    for folder in [Some(&request.output_path), request.audio_export_path.as_ref()].into_iter().flatten() {
        validate_user_path_str(folder)?;
    }

    let (cancel, item_cancels) =
        cancellations.lock().await.begin(OP_TYPE_BULK_VIDEO_CREATION, count)?;
    let result = crate::use_cases::create_bulk_videos(request, host, cancel, item_cancels).await;
    cancellations.lock().await.end(OP_TYPE_BULK_VIDEO_CREATION);
    result.map_err(|e| format!("{e:#}"))
}

pub async fn normalize_audio(
    audio_paths: Vec<String>,
    output_path: String,
    high_pass_filter: Option<bool>,
    add_suffix: Option<bool>,
    host: Arc<dyn Host>,
    cancellations: &CancellationState,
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

    let (cancel, _) = cancellations.lock().await.begin(OP_TYPE_AUDIO_NORMALIZATION, 0)?;
    // The whole operation, between two files too: a server must not leave halfway.
    let _running = Job::start();
    let total = audio_paths.len();
    host.emit(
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
        Some(host.clone()),
        Some(cancel),
    )
    .await;
    cancellations.lock().await.end(OP_TYPE_AUDIO_NORMALIZATION);
    let (successful, failed) = result.map_err(|e| format!("Failed to normalize audio files: {e:#}"))?;

    host.emit(
        "audio-normalization-complete",
        serde_json::json!({
            "total": total,
            "message": format!("Successfully normalized {} audio file(s)", successful.len())
        }),
    );
    Ok(serde_json::json!({ "successful": successful, "failed": failed }))
}
