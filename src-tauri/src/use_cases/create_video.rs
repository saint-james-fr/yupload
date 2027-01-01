use crate::domain::{BulkVideoRequest, BulkVideoResult, ImageInput, VideoConfig};
use crate::infrastructure::audio_metadata::AudioMetadata;
use crate::infrastructure::audio_normalizer::{normalize_audio_files_with_export, NormalizedAudio};
use crate::infrastructure::image_processor::render_frame;
use crate::infrastructure::video_creator::{create_video, EncodeControl, VideoRequest};
use crate::utils::{
    calculate_optimal_concurrency, predefined_backgrounds, progress, timeout, validate_file_size,
    validate_user_path_str, Job, TempFile, MAX_AUDIO_SIZE_BYTES,
};
use anyhow::{Context, Result};
use serde_json::json;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

/// One video of a batch.
struct Item {
    index: usize,
    /// The file the user chose: it names the video.
    source: String,
    /// What is encoded: the source, or its normalized copy.
    audio: PathBuf,
    image: ImageInput,
    output_path: String,
    config: VideoConfig,
    threads: usize,
    cancel: CancellationToken,
}

/// Makes one video per audio file. `cancel` stops the whole batch, `item_cancels` one video each.
/// A video that fails is reported and the others continue.
pub async fn create_bulk_videos(
    request: BulkVideoRequest,
    app_handle: AppHandle,
    cancel: CancellationToken,
    item_cancels: Vec<CancellationToken>,
) -> Result<BulkVideoResult> {
    let sources = request.audio_paths;
    anyhow::ensure!(!sources.is_empty(), "No audio files provided");
    anyhow::ensure!(sources.len() == request.image_inputs.len(), "Every audio file needs an image");
    let (max_concurrent, threads) = calculate_optimal_concurrency(sources.len(), Some(4));
    tracing::info!(
        "Creating {} video(s), {max_concurrent} at a time, {threads} thread(s) each",
        sources.len()
    );

    let mut normalized = NormalizedAudio::default();
    if request.normalize_audio.unwrap_or(false) {
        let _ = app_handle.emit(
            "audio-normalization-start",
            json!({
                "total": sources.len(),
                "message": format!("Normalizing {} audio file(s)...", sources.len())
            }),
        );
        let export_path = request.audio_export_path.filter(|_| request.export_normalized_audio == Some(true));
        normalized = normalize_audio_files_with_export(
            sources.clone(),
            max_concurrent,
            request.high_pass_filter.unwrap_or(false),
            export_path,
            Some(app_handle.clone()),
            Some(cancel.clone()),
        )
        .await?;

        let mut message = format!("Successfully normalized {} audio file(s)", normalized.temp.len());
        if !normalized.exported.is_empty() {
            message.push_str(&format!(" and exported {} file(s)", normalized.exported.len()));
        }
        let _ = app_handle.emit(
            "audio-normalization-complete",
            json!({
                "total": normalized.temp.len(),
                "exported": normalized.exported.len(),
                "message": message
            }),
        );
    }
    let normalized_paths: HashMap<&str, &Path> =
        normalized.temp.iter().map(|(source, file)| (source.as_str(), file.path())).collect();
    let errors: HashMap<&str, &str> =
        normalized.failed.iter().map(|(source, error)| (source.as_str(), error.as_str())).collect();

    let semaphore = Arc::new(Semaphore::new(max_concurrent));
    let mut handles = Vec::new();
    for (index, (source, image)) in sources.iter().zip(request.image_inputs).enumerate() {
        // Never fall back to the raw file: the user asked for normalized audio.
        let failure = errors.get(source.as_str()).map(|error| error.to_string());
        let item = Item {
            index,
            source: source.clone(),
            audio: normalized_paths.get(source.as_str()).map_or_else(|| source.into(), |p| p.to_path_buf()),
            image,
            output_path: request.output_path.clone(),
            config: request.config.clone(),
            threads,
            cancel: item_cancels.get(index).unwrap_or(&cancel).clone(),
        };
        let (semaphore, app_handle) = (semaphore.clone(), app_handle.clone());
        handles.push(tokio::spawn(async move {
            let outcome = match failure {
                Some(error) => Err(anyhow::anyhow!(error)),
                None => {
                    let _permit = semaphore.acquire_owned().await?;
                    let app = app_handle.clone();
                    tokio::task::spawn_blocking(move || {
                        let _running = Job::start();
                        render(&item, &app)
                    })
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|result| result)
                }
            };
            let payload = match &outcome {
                Ok(file) => json!({ "index": index, "success": true, "output_file": file }),
                Err(error) => json!({ "index": index, "success": false, "error": format!("{error:#}") }),
            };
            let _ = app_handle.emit("video-progress-complete", payload);
            outcome
        }));
    }

    let mut result = BulkVideoResult {
        created: Vec::new(),
        failed: Vec::new(),
        exported_audio_files: normalized.exported.clone(),
        failed_exports: normalized.failed_exports.clone(),
    };
    for (position, (source, handle)) in sources.iter().zip(handles).enumerate() {
        match handle.await.map_err(anyhow::Error::from).and_then(|outcome| outcome) {
            Ok(file) => result.created.push((position, file)),
            Err(error) => result.failed.push((source.clone(), format!("{error:#}"))),
        }
    }
    if cancel.is_cancelled() {
        anyhow::bail!("Operation cancelled");
    }
    Ok(result)
}

/// Draws the picture, then encodes the video. Returns its path.
fn render(item: &Item, app_handle: &AppHandle) -> Result<String> {
    let check_cancelled = || {
        anyhow::ensure!(!item.cancel.is_cancelled(), "Cancelled");
        Ok(())
    };
    let report = |percent: u8, message: &str| {
        let payload = json!({ "index": item.index, "progress": percent, "message": message });
        let _ = app_handle.emit("video-progress-update", payload);
    };

    check_cancelled()?;
    let source = Path::new(&item.source);
    let _ = app_handle.emit(
        "video-progress-start",
        json!({
            "index": item.index,
            "audio_path": item.source,
            "audio_name": source.file_stem().and_then(|s| s.to_str()).unwrap_or("unknown")
        }),
    );
    let image = &item.image;
    for path in [Some(&item.source), image.image_path.as_ref(), image.background_path.as_ref()] {
        path.map_or(Ok(()), |path| validate_user_path_str(path)).map_err(anyhow::Error::msg)?;
    }
    validate_file_size(source, MAX_AUDIO_SIZE_BYTES)?;

    report(progress::IMAGE_PROCESSING, "Processing image...");
    let predefined = image.background_predefined_id.as_deref();
    let background = predefined
        .and_then(|id| predefined_backgrounds::resolve(app_handle, id))
        .or_else(|| image.background_path.clone())
        .or_else(|| image.background_url.clone());
    let frame = TempFile::new("frame", "jpg")?;
    render_frame(
        image.image_path.as_deref().or(image.image_url.as_deref()),
        background.as_deref(),
        image.image_style.unwrap_or_default(),
        image.fit_mode.unwrap_or_default(),
        item.config.width,
        item.config.height,
    )
    .and_then(|picture| Ok(picture.save(frame.path())?))
    .context("Failed to process image")?;
    check_cancelled()?;

    report(progress::VIDEO_ENCODING, "Encoding video...");
    let on_progress = encoding_reporter(|percent| report(percent, "Encoding video..."));
    create_video(
        &VideoRequest {
            image_path: frame.path().to_string_lossy().into_owned(),
            audio_path: item.audio.to_string_lossy().into_owned(),
            title: AudioMetadata::title_of(source),
            output_path: item.output_path.clone(),
            config: item.config.clone(),
        },
        Some(app_handle),
        Some(item.threads),
        EncodeControl {
            cancelled: &|| item.cancel.is_cancelled(),
            on_progress: &on_progress,
            timeout: timeout::VIDEO_CREATION,
        },
    )
}

/// Maps FFmpeg's progress onto the encoding share of a video's progress bar,
/// reporting each new percentage once.
fn encoding_reporter(emit: impl Fn(u8)) -> impl Fn(f64) {
    let last = Cell::new(progress::VIDEO_ENCODING);
    move |done| {
        let span = f64::from(progress::COMPLETE - 1 - progress::VIDEO_ENCODING);
        let percent = progress::VIDEO_ENCODING + (done * span) as u8;
        if percent > last.get() {
            last.set(percent);
            emit(percent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::encoding_reporter;
    use std::cell::RefCell;

    #[test]
    fn encoding_progress_fills_the_second_half_of_the_bar_without_repeats() {
        let reported = RefCell::new(Vec::new());
        let report = encoding_reporter(|percent| reported.borrow_mut().push(percent));
        for done in [0.0, 0.001, 0.5, 0.5, 0.4, 1.0] {
            report(done);
        }
        assert_eq!(*reported.borrow(), vec![74, 99]);
    }
}
