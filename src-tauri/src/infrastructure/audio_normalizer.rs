use crate::utils::{
    check_disk_space, create_hidden_command, estimate_normalized_audio_size, find_unique_filename,
    get_ffmpeg_path_optional, timeout, validate_file_size, MAX_AUDIO_SIZE_BYTES,
};
use anyhow::{Context, Result};
use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tauri::Emitter;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

/// 1 dB of headroom, so that lossy encoding (YouTube, MP3) is unlikely to clip (EBU R128 ceiling).
const TARGET_TRUE_PEAK_DBTP: f64 = -1.0;
/// Applied before measuring as well as before the gain: upmixing mono to stereo lowers it by
/// 3 dB. Float samples, so that the high-pass filter cannot clip.
const OUTPUT_LAYOUT: &str = "aformat=sample_fmts=flt:channel_layouts=stereo,";
const HIGH_PASS_FILTER: &str = "highpass=f=30,";
/// Used for its measurements only: applying `loudnorm` in one pass changes the gain over time.
const MEASURE_PEAK: &str = "loudnorm=print_format=json";
const WAV_ENCODE: &[&str] = &["-ar", "44100", "-ac", "2", "-sample_fmt", "s16"];

/// FFmpeg encode args for step 4 (volume-adjusted output). Output format matches input extension.
fn encode_args_for_extension(ext: &str) -> &'static [&'static str] {
    match ext {
        "mp3" => &[
            "-ar",
            "44100",
            "-ac",
            "2",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "320k",
        ],
        "wav" => WAV_ENCODE,
        "flac" => &["-ar", "44100", "-ac", "2", "-c:a", "flac"],
        "m4a" | "aac" => &["-ar", "44100", "-ac", "2", "-c:a", "aac", "-b:a", "256k"],
        "ogg" => &[
            "-ar",
            "44100",
            "-ac",
            "2",
            "-c:a",
            "libvorbis",
            "-q:a",
            "10",
        ],
        "aif" | "aiff" => &[
            "-ar",
            "44100",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16be",
            "-f",
            "aiff",
        ],
        _ => WAV_ENCODE,
    }
}

/// Runs FFmpeg and returns its status and log, killing it as soon as `cancel` fires.
fn run_unless_cancelled(cmd: &mut Command, cancel: Option<&CancellationToken>) -> Result<(ExitStatus, String)> {
    let cancelled = || cancel.is_some_and(CancellationToken::is_cancelled);
    if cancelled() {
        anyhow::bail!("Operation cancelled");
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    // Drained on its own thread, so that a full pipe cannot stall FFmpeg.
    let mut stderr = child.stderr.take().context("FFmpeg stderr not captured")?;
    let log = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok((status, log.join().unwrap_or_default()));
        }
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Operation cancelled");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Peak-normalizes a single audio file: one constant gain brings its true peak to the target.
/// No loudness matching, compression or limiting, so dynamics are untouched.
pub fn normalize_audio_file(
    input_path: &str,
    output_path: &str,
    high_pass_filter: bool,
    app_handle: Option<&tauri::AppHandle>,
    cancel: Option<&CancellationToken>,
) -> Result<()> {
    // Validate input file size
    let input_path_buf = Path::new(input_path);
    validate_file_size(input_path_buf, MAX_AUDIO_SIZE_BYTES)
        .with_context(|| format!("Input audio file too large: {}", input_path))?;

    // Get input file size to estimate output size
    let input_size = std::fs::metadata(input_path_buf)
        .with_context(|| "Failed to get input file metadata")?
        .len();

    let estimated_output_size = estimate_normalized_audio_size(input_size);

    // Check disk space for output
    let output_path_buf = Path::new(output_path);
    if let Some(parent) = output_path_buf.parent() {
        check_disk_space(parent, estimated_output_size)
            .with_context(|| "Not enough disk space for audio normalization")?;
    }

    // Use Tauri PathResolver if AppHandle is available, otherwise fallback
    let ffmpeg_path = get_ffmpeg_path_optional(app_handle);
    let high_pass = if high_pass_filter { HIGH_PASS_FILTER } else { "" };
    let filters = format!("{OUTPUT_LAYOUT}{high_pass}");

    // Step 1: measure
    let mut measure = create_hidden_command(&ffmpeg_path);
    measure
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(input_path)
        .arg("-af")
        .arg(format!("{filters}{MEASURE_PEAK}"))
        .args(["-f", "null", "-"]);
    let (status, stderr) = run_unless_cancelled(&mut measure, cancel)
        .with_context(|| format!("Failed to execute FFmpeg to measure: {}", input_path))?;
    if !status.success() {
        anyhow::bail!("FFmpeg measurement error for {}: {}", input_path, stderr);
    }
    let gain = constant_gain(&stderr)
        .with_context(|| format!("No peak measurement for {}: {}", input_path, stderr))?;

    // Step 2: apply it and encode to the target format (matches the input extension)
    let ext = output_path_buf
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("wav")
        .to_lowercase();
    let mut apply = create_hidden_command(&ffmpeg_path);
    apply
        .args(["-loglevel", "error", "-i"])
        .arg(input_path)
        .arg("-af")
        .arg(format!("{filters}volume={gain:.2}dB"))
        .args(encode_args_for_extension(&ext))
        .arg(output_path);
    // Only a file this run created may be removed.
    let existed = output_path_buf.exists();
    let applied = run_unless_cancelled(&mut apply, cancel);
    if !matches!(&applied, Ok((status, _)) if status.success()) && !existed {
        let _ = std::fs::remove_file(output_path_buf);
    }
    let (status, stderr) =
        applied.with_context(|| format!("Failed to execute FFmpeg to normalize: {}", input_path))?;
    if !status.success() {
        anyhow::bail!("FFmpeg normalization error for {}: {}", input_path, stderr);
    }

    // Validate output file
    validate_file_size(output_path_buf, MAX_AUDIO_SIZE_BYTES)
        .with_context(|| "Output audio file exceeds maximum size")?;

    Ok(())
}

/// The gain in dB to apply, from the JSON that `loudnorm` prints at the end of its log.
fn constant_gain(log: &str) -> Option<f64> {
    let measured: serde_json::Value = serde_json::from_str(&log[log.rfind('{')?..=log.rfind('}')?]).ok()?;
    let true_peak = measured["input_tp"].as_str()?.parse::<f64>().ok()?;
    let gain = TARGET_TRUE_PEAK_DBTP - true_peak;
    // Silence measures as -inf: leave it alone.
    Some(if gain.is_finite() { gain } else { 0.0 })
}

/// Normalizes multiple audio files in parallel and saves to output directory
/// Returns successful results, failures are collected separately
pub async fn normalize_audio_files_to_directory(
    audio_paths: Vec<String>,
    output_dir: &str,
    max_jobs: usize,
    high_pass_filter: bool,
    add_suffix: bool,
    app_handle: Option<tauri::AppHandle>,
    cancel_token: Option<tokio_util::sync::CancellationToken>,
) -> Result<(Vec<(String, String)>, Vec<(String, String)>)> {
    use std::path::Path;

    let semaphore = Arc::new(Semaphore::new(max_jobs));
    let mut handles = Vec::new();

    let output_path = Path::new(output_dir);
    // Ensure output directory exists
    std::fs::create_dir_all(output_path)
        .with_context(|| format!("Failed to create output directory: {}", output_dir))?;

    // Check disk space before starting
    let total_input_size: u64 = audio_paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|m| m.len())
        .sum();
    let estimated_total_output =
        estimate_normalized_audio_size(total_input_size) * audio_paths.len() as u64;
    check_disk_space(output_path, estimated_total_output)
        .with_context(|| "Not enough disk space for batch audio normalization")?;

    for audio_path in audio_paths.iter() {
        // Check cancellation before spawning each normalization task
        if let Some(ref token) = cancel_token {
            if token.is_cancelled() {
                tracing::info!("Cancellation detected, stopping audio normalization");
                anyhow::bail!("Operation cancelled");
            }
        }

        let audio_path_clone = audio_path.clone();
        let output_dir_clone = output_dir.to_string();
        let semaphore_clone = semaphore.clone();
        let high_pass_filter_clone = high_pass_filter;
        let add_suffix_clone = add_suffix;
        let app_handle_clone = app_handle.clone();
        let cancel_clone = cancel_token.clone();

        let handle = tokio::spawn(async move {
            let _permit = semaphore_clone.acquire().await.unwrap();

            // Create output path preserving original filename and extension (input format respected)
            let input_path = Path::new(&audio_path_clone);
            let file_stem = input_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("audio");
            let ext = input_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("wav")
                .to_lowercase();
            let base_name = if add_suffix_clone {
                format!("{}-normalized", file_stem)
            } else {
                file_stem.to_string()
            };
            let output_dir_path = Path::new(&output_dir_clone);

            // Find unique filename in case of duplicates; output extension matches input
            let output_path = find_unique_filename(output_dir_path, &base_name, &ext);
            let output_path_str = output_path.to_string_lossy().to_string();

            // Normalize the file with timeout - pass AppHandle if available
            let audio_path_for_task = audio_path_clone.clone();
            let output_path_for_task = output_path_str.clone();
            let normalize_task = tokio::task::spawn_blocking(move || {
                normalize_audio_file(
                    &audio_path_for_task,
                    &output_path_for_task,
                    high_pass_filter_clone,
                    app_handle_clone.as_ref(),
                    cancel_clone.as_ref(),
                )
            });

            match tokio::time::timeout(timeout::AUDIO_NORMALIZATION, normalize_task).await {
                Ok(Ok(Ok(()))) => Ok((audio_path_clone, output_path_str)),
                Ok(Ok(Err(e))) => Err((audio_path_clone, format!("{}", e))),
                Ok(Err(e)) => Err((audio_path_clone, format!("Task error: {}", e))),
                Err(_) => Err((
                    audio_path_clone,
                    "Audio normalization timed out after 5 minutes".to_string(),
                )),
            }
        });

        handles.push(handle);
    }

    // Wait for all tasks to complete and collect results
    let mut successful = Vec::new();
    let mut failed = Vec::new();

    for handle in handles {
        // Check cancellation before waiting for each task result
        if let Some(ref token) = cancel_token {
            if token.is_cancelled() {
                tracing::info!("Cancellation detected while collecting normalization results");
                anyhow::bail!("Operation cancelled");
            }
        }

        match handle.await {
            Ok(Ok((original, normalized))) => successful.push((original, normalized)),
            Ok(Err((original, error))) => failed.push((original, error)),
            Err(e) => {
                // Task error - we don't have the original path here, so we'll skip it
                // This shouldn't happen in normal operation
                tracing::error!("Task error during normalization: {}", e);
            }
        }
    }

    // The last files may have been stopped by a cancellation that no check above has seen.
    if cancel_token.as_ref().is_some_and(CancellationToken::is_cancelled) {
        anyhow::bail!("Operation cancelled");
    }

    Ok((successful, failed))
}

/// Normalizes multiple audio files in parallel (creates temp files for video creation)
pub async fn normalize_audio_files_parallel(
    audio_paths: Vec<String>,
    max_jobs: usize,
    high_pass_filter: bool,
    app_handle: Option<tauri::AppHandle>,
    cancel_token: Option<tokio_util::sync::CancellationToken>,
) -> Result<Vec<(String, String)>> {
    let semaphore = Arc::new(Semaphore::new(max_jobs));
    let mut handles = Vec::new();

    let temp_dir = std::env::temp_dir();

    // Check disk space before starting
    let total_input_size: u64 = audio_paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|m| m.len())
        .sum();
    let estimated_total_output =
        estimate_normalized_audio_size(total_input_size) * audio_paths.len() as u64;
    check_disk_space(&temp_dir, estimated_total_output)
        .with_context(|| "Not enough disk space for audio normalization")?;

    for (index, audio_path) in audio_paths.iter().enumerate() {
        // Check cancellation before spawning each normalization task
        if let Some(ref token) = cancel_token {
            if token.is_cancelled() {
                tracing::info!("Cancellation detected, stopping audio normalization");
                anyhow::bail!("Operation cancelled");
            }
        }

        let audio_path_clone = audio_path.clone();
        let semaphore_clone = semaphore.clone();
        let temp_dir_clone = temp_dir.clone();
        let high_pass_filter_clone = high_pass_filter;
        let app_handle_clone = app_handle.clone();
        let cancel_clone = cancel_token.clone();

        let handle = tokio::spawn(async move {
            let _permit = semaphore_clone.acquire().await.unwrap();

            // Create temp output path with unique name to avoid conflicts
            let input_path = Path::new(&audio_path_clone);
            let file_stem = input_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("audio");
            let pid = std::process::id();
            let filename = format!("normalized_{}_{}_{}.wav", pid, index, file_stem);
            let output_path = temp_dir_clone.join(filename);
            let output_path_str = output_path.to_string_lossy().to_string();

            // Normalize the file with timeout - pass AppHandle if available
            let audio_path_for_task = audio_path_clone.clone();
            let output_path_for_task = output_path_str.clone();
            let normalize_task = tokio::task::spawn_blocking(move || {
                normalize_audio_file(
                    &audio_path_for_task,
                    &output_path_for_task,
                    high_pass_filter_clone,
                    app_handle_clone.as_ref(),
                    cancel_clone.as_ref(),
                )
            });

            match tokio::time::timeout(timeout::AUDIO_NORMALIZATION, normalize_task).await {
                Ok(Ok(Ok(()))) => Ok((audio_path_clone, output_path_str)),
                Ok(Ok(Err(e))) => Err(format!("Failed to normalize {}: {}", audio_path_clone, e)),
                Ok(Err(e)) => Err(format!("Task error: {}", e)),
                Err(_) => Err(format!(
                    "Audio normalization timed out after 5 minutes: {}",
                    audio_path_clone
                )),
            }
        });

        handles.push(handle);
    }

    // Wait for all tasks to complete
    let mut results = Vec::new();
    for handle in handles {
        // Check cancellation before waiting for each task result
        if let Some(ref token) = cancel_token {
            if token.is_cancelled() {
                tracing::info!("Cancellation detected while collecting normalization results");
                anyhow::bail!("Operation cancelled");
            }
        }

        match handle.await {
            Ok(Ok((original, normalized))) => results.push((original, normalized)),
            Ok(Err(e)) => anyhow::bail!("{}", e),
            Err(e) => anyhow::bail!("Task error: {}", e),
        }
    }

    // The last files may have been stopped by a cancellation that no check above has seen.
    if cancel_token.as_ref().is_some_and(CancellationToken::is_cancelled) {
        anyhow::bail!("Operation cancelled");
    }

    Ok(results)
}

/// Outcome of [`normalize_audio_files_with_export`], keyed by source path.
#[derive(Debug, Default)]
pub struct NormalizedAudio {
    /// (source, normalized temp file)
    pub temp: Vec<(String, String)>,
    /// Files written to the export folder.
    pub exported: Vec<String>,
    /// (source, error): not normalized, so no video may be made from it.
    pub failed: Vec<(String, String)>,
    /// (source, error): normalized, but the export copy could not be written.
    pub failed_exports: Vec<(String, String)>,
}

/// Normalizes audio files with dual output: temp files for video creation + optional permanent export
/// A file that fails is reported and left out; the others continue.
pub async fn normalize_audio_files_with_export(
    audio_paths: Vec<String>,
    max_jobs: usize,
    high_pass_filter: bool,
    export_path: Option<String>,
    app_handle: Option<tauri::AppHandle>,
    cancel_token: Option<tokio_util::sync::CancellationToken>,
) -> Result<NormalizedAudio> {
    let semaphore = Arc::new(Semaphore::new(max_jobs));
    let mut handles = Vec::new();

    let temp_dir = std::env::temp_dir();

    // If export is requested, ensure export directory exists
    if let Some(ref export_dir) = export_path {
        let export_path_buf = Path::new(export_dir);
        std::fs::create_dir_all(export_path_buf)
            .with_context(|| format!("Failed to create export directory: {}", export_dir))?;
    }

    // Check disk space before starting
    let total_input_size: u64 = audio_paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|m| m.len())
        .sum();
    let estimated_total_output =
        estimate_normalized_audio_size(total_input_size) * audio_paths.len() as u64;
    
    // Check temp directory space
    check_disk_space(&temp_dir, estimated_total_output)
        .with_context(|| "Not enough disk space for temporary audio normalization files")?;
    
    // Check export directory space if needed
    if let Some(ref export_dir) = export_path {
        check_disk_space(Path::new(export_dir), estimated_total_output)
            .with_context(|| "Not enough disk space for audio export")?;
    }

    for (index, audio_path) in audio_paths.iter().enumerate() {
        // Check cancellation before spawning each normalization task
        if let Some(ref token) = cancel_token {
            if token.is_cancelled() {
                tracing::info!("Cancellation detected, stopping audio normalization");
                anyhow::bail!("Operation cancelled");
            }
        }

        let audio_path_clone = audio_path.clone();
        let semaphore_clone = semaphore.clone();
        let temp_dir_clone = temp_dir.clone();
        let export_path_clone = export_path.clone();
        let high_pass_filter_clone = high_pass_filter;
        let app_handle_clone = app_handle.clone();
        let cancel_clone = cancel_token.clone();

        let handle = tokio::spawn(async move {
            let _permit = semaphore_clone.acquire().await.unwrap();

            // Create temp output path with unique name to avoid conflicts
            let input_path = Path::new(&audio_path_clone);
            let file_stem = input_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("audio");
            let pid = std::process::id();
            let temp_filename = format!("normalized_{}_{}_{}.wav", pid, index, file_stem);
            let temp_output_path = temp_dir_clone.join(&temp_filename);

            // Normalize to temp file first
            let temp_result = tokio::task::spawn_blocking({
                let audio_path_clone = audio_path_clone.clone();
                let temp_output_path_clone = temp_output_path.clone();
                let app_handle_clone = app_handle_clone.clone();
                move || {
                    normalize_audio_file(
                        &audio_path_clone,
                        temp_output_path_clone.to_str().unwrap(),
                        high_pass_filter_clone,
                        app_handle_clone.as_ref(),
                        cancel_clone.as_ref(),
                    )
                }
            })
            .await;

            match temp_result {
                Ok(Ok(())) => {
                    let temp_path_str = temp_output_path.to_string_lossy().to_string();
                    let export = match export_path_clone {
                        Some(export_dir) => Some(
                            tokio::task::spawn_blocking({
                                let source = audio_path_clone.clone();
                                let normalized = temp_output_path.clone();
                                let app_handle = app_handle_clone.clone();
                                move || export_normalized(&normalized, &source, &export_dir, app_handle.as_ref())
                            })
                            .await
                            .map_err(anyhow::Error::from)
                            .and_then(|result| result)
                            .map_err(|e| e.to_string()),
                        ),
                        None => None,
                    };

                    if let (Some(Ok(path)), Some(app_handle)) = (&export, &app_handle_clone) {
                        let _ = app_handle.emit(
                            "audio-export-progress",
                            serde_json::json!({
                                "file": audio_path_clone,
                                "exported_path": path,
                                "message": format!("Exported normalized audio: {}", file_stem)
                            }),
                        );
                    }

                    (audio_path_clone, Ok((temp_path_str, export)))
                }
                Ok(Err(e)) => (audio_path_clone, Err(format!("Normalization failed: {e}"))),
                Err(e) => (audio_path_clone, Err(format!("Normalization task failed: {e}"))),
            }
        });

        handles.push(handle);
    }

    let mut results = NormalizedAudio::default();

    for handle in handles {
        let (source, outcome) = handle.await.context("Normalization task panicked")?;
        match outcome {
            Ok((temp_path, export)) => {
                results.temp.push((source.clone(), temp_path));
                match export {
                    Some(Ok(path)) => results.exported.push(path),
                    Some(Err(error)) => {
                        tracing::warn!("Failed to export a normalized file: {}", error);
                        results.failed_exports.push((source, error));
                    }
                    None => {}
                }
            }
            Err(error) => {
                tracing::error!("Audio normalization error: {}", error);
                results.failed.push((source, error));
            }
        }
    }

    if cancel_token.as_ref().is_some_and(CancellationToken::is_cancelled) {
        for (_, temp) in &results.temp {
            let _ = std::fs::remove_file(temp);
        }
        anyhow::bail!("Operation cancelled");
    }

    Ok(results)
}

/// Converts an already normalized WAV to the format of its source, in the export folder.
fn export_normalized(
    normalized: &Path,
    source: &str,
    export_dir: &str,
    app_handle: Option<&tauri::AppHandle>,
) -> Result<String> {
    let source = Path::new(source);
    let file_stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
    let extension = source.extension().and_then(|s| s.to_str()).unwrap_or("wav");
    let output_path = find_unique_filename(Path::new(export_dir), &format!("{file_stem}-normalized"), extension);

    let output = create_hidden_command(get_ffmpeg_path_optional(app_handle))
        .arg("-i")
        .arg(normalized)
        .args(encode_args_for_extension(&extension.to_lowercase()))
        .args(["-loglevel", "error"])
        .arg(&output_path)
        .output()
        .context("Failed to execute FFmpeg for the export")?;

    if !output.status.success() {
        let _ = std::fs::remove_file(&output_path);
        anyhow::bail!("FFmpeg export error: {}", String::from_utf8_lossy(&output.stderr));
    }

    Ok(output_path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::constant_gain;

    fn log(true_peak: &str) -> String {
        format!("[Parsed_loudnorm_0]\n{{\n\"input_i\" : \"-30.0\",\n\"input_tp\" : \"{true_peak}\"\n}}\n")
    }

    #[test]
    fn gain_brings_the_true_peak_to_the_target() {
        assert_eq!(constant_gain(&log("-20.0")), Some(19.0));
        assert_eq!(constant_gain(&log("0.2")), Some(-1.2));
        assert_eq!(constant_gain(&log("-inf")), Some(0.0));
        assert_eq!(constant_gain("no measurement"), None);
    }
}
