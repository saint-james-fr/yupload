use crate::utils::{
    create_hidden_command, failure_reason, ffmpeg_path, run_killable, timeout, validate_file_size, Job, TempFile,
    MAX_AUDIO_SIZE_BYTES,
};
use anyhow::{Context, Result};
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::sync::Arc;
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

/// Encoding in the format of the file's extension. A cover is a video stream: the MP3, FLAC and
/// AIFF encoders keep it, M4A needs it copied, and raw AAC and OGG cannot hold one.
fn encode_args_for_extension(ext: &str) -> &'static [&'static str] {
    match ext {
        "mp3" => &["-c:a", "libmp3lame", "-b:a", "320k"],
        "flac" => &["-c:a", "flac"],
        "m4a" => &["-c:v", "copy", "-c:a", "aac", "-b:a", "256k"],
        "aac" => &["-vn", "-c:a", "aac", "-b:a", "256k"],
        "ogg" => &["-vn", "-c:a", "libvorbis", "-q:a", "10"],
        "aif" | "aiff" => &["-c:a", "pcm_s16be", "-f", "aiff"],
        _ => &["-sample_fmt", "s16"],
    }
}

fn run(cmd: &mut Command, cancel: Option<&CancellationToken>) -> Result<(ExitStatus, String)> {
    let cancelled = || cancel.is_some_and(CancellationToken::is_cancelled);
    run_killable(cmd, timeout::AUDIO_NORMALIZATION, &cancelled, &|_| {})
}

/// Encodes `input` to `output`, in the format of its extension, with `extra` arguments before.
fn encode(
    input: &Path,
    extra: &[&str],
    output: &Path,
    app_handle: Option<&tauri::AppHandle>,
    cancel: Option<&CancellationToken>,
) -> Result<()> {
    let extension = output.extension().and_then(|s| s.to_str()).unwrap_or("wav").to_lowercase();
    let mut cmd = create_hidden_command(ffmpeg_path(app_handle));
    // `-y`: the caller reserved the output, as an empty file.
    cmd.args(["-loglevel", "error", "-y", "-i"])
        .arg(input)
        .args(extra)
        .args(["-ar", "44100", "-ac", "2"])
        .args(encode_args_for_extension(&extension))
        .arg(output);
    let (status, log) = run(&mut cmd, cancel)?;
    anyhow::ensure!(status.success(), "FFmpeg encoding error: {}", failure_reason(&log));
    Ok(())
}

/// Peak-normalizes a single audio file: one constant gain brings its true peak to the target.
/// No loudness matching, compression or limiting, so dynamics are untouched.
/// Writes over `output_path`, which the caller reserved.
pub fn normalize_audio_file(
    input_path: &str,
    output_path: &str,
    high_pass_filter: bool,
    app_handle: Option<&tauri::AppHandle>,
    cancel: Option<&CancellationToken>,
) -> Result<()> {
    let input = Path::new(input_path);
    validate_file_size(input, MAX_AUDIO_SIZE_BYTES)
        .with_context(|| format!("Input audio file too large: {input_path}"))?;
    let high_pass = if high_pass_filter { HIGH_PASS_FILTER } else { "" };
    let filters = format!("{OUTPUT_LAYOUT}{high_pass}");

    let mut measure = create_hidden_command(ffmpeg_path(app_handle));
    measure
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(input)
        .arg("-af")
        .arg(format!("{filters}{MEASURE_PEAK}"))
        .args(["-vn", "-f", "null", "-"]);
    let (status, log) = run(&mut measure, cancel)?;
    anyhow::ensure!(status.success(), "FFmpeg measurement error: {}", failure_reason(&log));
    let gain = constant_gain(&log)
        .with_context(|| format!("No peak measurement: {}", failure_reason(&log)))?;

    let filters = format!("{filters}volume={gain:.2}dB");
    encode(input, &["-af", &filters], Path::new(output_path), app_handle, cancel)
}

/// The gain in dB to apply, from the JSON that `loudnorm` prints at the end of its log.
fn constant_gain(log: &str) -> Option<f64> {
    let measured: serde_json::Value = serde_json::from_str(&log[log.rfind('{')?..=log.rfind('}')?]).ok()?;
    let true_peak = measured["input_tp"].as_str()?.parse::<f64>().ok()?;
    let gain = TARGET_TRUE_PEAK_DBTP - true_peak;
    // Silence measures as -inf: leave it alone.
    Some(if gain.is_finite() { gain } else { 0.0 })
}

/// Runs `job` on each path, at most `max_jobs` at a time. Results come back in order.
/// Fails as a whole only when cancelled.
async fn for_each_file<T: Send + 'static>(
    paths: Vec<String>,
    max_jobs: usize,
    cancel: Option<&CancellationToken>,
    job: impl Fn(&Path) -> Result<T> + Send + Sync + 'static,
) -> Result<Vec<(String, Result<T>)>> {
    let job = Arc::new(job);
    let semaphore = Arc::new(Semaphore::new(max_jobs.max(1)));
    let handles: Vec<_> = paths
        .iter()
        .map(|path| {
            let (job, semaphore, path) = (job.clone(), semaphore.clone(), path.clone());
            tokio::spawn(async move {
                let _permit = semaphore.acquire_owned().await?;
                tokio::task::spawn_blocking(move || {
                    let _running = Job::start();
                    job(Path::new(&path))
                })
                .await?
            })
        })
        .collect();

    let mut results = Vec::with_capacity(paths.len());
    for (path, handle) in paths.into_iter().zip(handles) {
        results.push((path, handle.await.map_err(anyhow::Error::from).and_then(|result| result)));
    }
    if cancel.is_some_and(CancellationToken::is_cancelled) {
        anyhow::bail!("Operation cancelled");
    }
    Ok(results)
}

/// A free name for `source` in `dir`, in the same format.
fn reserve_output(source: &Path, dir: &Path, suffix: &str) -> Result<TempFile> {
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
    let extension = source.extension().and_then(|s| s.to_str()).unwrap_or("wav").to_lowercase();
    TempFile::reserve(dir, &format!("{stem}{suffix}"), &extension)
}

/// Normalizes audio files into a folder, in their own format.
/// Returns the files written and, for each failure, (source, error).
pub async fn normalize_audio_files_to_directory(
    audio_paths: Vec<String>,
    output_dir: &str,
    max_jobs: usize,
    high_pass_filter: bool,
    add_suffix: bool,
    app_handle: Option<tauri::AppHandle>,
    cancel_token: Option<CancellationToken>,
) -> Result<(Vec<String>, Vec<(String, String)>)> {
    let dir = Path::new(output_dir).to_path_buf();
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("Failed to create output directory: {output_dir}"))?;
    let suffix = if add_suffix { "-normalized" } else { "" };
    let cancel = cancel_token.clone();

    let results = for_each_file(audio_paths, max_jobs, cancel_token.as_ref(), move |source| {
        let output = reserve_output(source, &dir, suffix)?;
        normalize_audio_file(
            &source.to_string_lossy(),
            &output.path().to_string_lossy(),
            high_pass_filter,
            app_handle.as_ref(),
            cancel.as_ref(),
        )?;
        Ok(output.keep().to_string_lossy().into_owned())
    })
    .await?;

    let mut written = Vec::new();
    let mut failed = Vec::new();
    for (source, result) in results {
        match result {
            Ok(path) => written.push(path),
            Err(error) => failed.push((source, format!("{error:#}"))),
        }
    }
    Ok((written, failed))
}

/// Outcome of [`normalize_audio_files_with_export`], keyed by source path.
#[derive(Debug, Default)]
pub struct NormalizedAudio {
    /// (source, normalized file, deleted when dropped)
    pub temp: Vec<(String, TempFile)>,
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
    cancel_token: Option<CancellationToken>,
) -> Result<NormalizedAudio> {
    if let Some(export_dir) = &export_path {
        std::fs::create_dir_all(export_dir)
            .with_context(|| format!("Failed to create export directory: {export_dir}"))?;
    }
    let cancel = cancel_token.clone();

    let files = for_each_file(audio_paths, max_jobs, cancel_token.as_ref(), move |source| {
        let normalized = TempFile::new("normalized", "wav")?;
        normalize_audio_file(
            &source.to_string_lossy(),
            &normalized.path().to_string_lossy(),
            high_pass_filter,
            app_handle.as_ref(),
            cancel.as_ref(),
        )?;
        let exported = export_path.as_ref().map(|dir| {
            let output = reserve_output(source, Path::new(dir), "-normalized")?;
            encode(normalized.path(), &[], output.path(), app_handle.as_ref(), cancel.as_ref())?;
            anyhow::Ok(output.keep().to_string_lossy().into_owned())
        });
        Ok((normalized, exported))
    })
    .await?;

    let mut results = NormalizedAudio::default();
    for (source, outcome) in files {
        match outcome {
            Ok((normalized, exported)) => {
                match exported {
                    Some(Ok(path)) => results.exported.push(path),
                    Some(Err(error)) => {
                        tracing::warn!("Failed to export a normalized file: {error:#}");
                        results.failed_exports.push((source.clone(), format!("{error:#}")));
                    }
                    None => {}
                }
                results.temp.push((source, normalized));
            }
            Err(error) => {
                tracing::error!("Audio normalization error: {error:#}");
                results.failed.push((source, format!("Normalization failed: {error:#}")));
            }
        }
    }
    Ok(results)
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
