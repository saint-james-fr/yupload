use crate::domain::VideoConfig;
use crate::utils::{create_hidden_command, failure_reason, ffmpeg_path, run_killable, TempFile};
use anyhow::Result;
use lofty::prelude::*;
use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

/// Frames per second. The picture never changes: more only costs encoding time.
const STILL_FRAME_RATE: &str = "2";
/// Most file systems stop at 255 bytes: this leaves room for a suffix and the extension.
const MAX_NAME_BYTES: usize = 200;

/// One still picture and one audio file.
pub struct VideoRequest {
    pub image_path: String,
    pub audio_path: String,
    /// Names the file.
    pub title: String,
    /// Folder of the video.
    pub output_path: String,
    pub config: VideoConfig,
}

/// How the caller follows and stops a running encode.
pub struct EncodeControl<'a> {
    /// Polled while FFmpeg runs; `true` kills it.
    pub cancelled: &'a dyn Fn() -> bool,
    /// Share of the audio already encoded, from 0.0 to 1.0.
    pub on_progress: &'a dyn Fn(f64),
    pub timeout: Duration,
}

/// Makes the video and returns its path. No file is left behind when it fails.
pub fn create_video(
    request: &VideoRequest,
    app_handle: Option<&tauri::AppHandle>,
    max_threads: Option<usize>,
    control: EncodeControl,
) -> Result<String> {
    let output = TempFile::reserve(
        Path::new(&request.output_path),
        &sanitize_filename(&request.title),
        "mp4",
    )?;
    let duration = lofty::read_from_path(&request.audio_path)
        .map(|file| file.properties().duration())
        .ok()
        .filter(|duration| !duration.is_zero());

    let mut cmd = create_hidden_command(ffmpeg_path(app_handle));
    cmd.args(["-nostats", "-progress", "pipe:1", "-y"]);
    cmd.args(["-loop", "1", "-framerate", STILL_FRAME_RATE]);
    // The loop stops with the sound. Not `-shortest`: from FFmpeg 7 it lets a low frame
    // rate run about 25 s past the end. Limiting the image can never cut the audio.
    if let Some(duration) = duration {
        cmd.arg("-t").arg(format!("{:.3}", duration.as_secs_f64()));
    }
    cmd.arg("-i").arg(&request.image_path);
    cmd.arg("-i").arg(&request.audio_path);
    cmd.args(["-map", "0:v", "-map", "1:a"]);
    // ~2x faster than 'medium' with only ~10% larger file size
    cmd.args(["-c:v", "libx264", "-preset", "fast", "-crf", "23"]);
    cmd.args(["-tune", "stillimage", "-pix_fmt", "yuv420p"]);
    if let Some(threads) = max_threads {
        cmd.arg("-threads").arg(threads.to_string());
    }
    cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    if duration.is_none() {
        cmd.arg("-shortest"); // the image would otherwise loop forever
    }
    cmd.arg("-s").arg(format!("{}x{}", request.config.width, request.config.height));
    cmd.args(["-r", STILL_FRAME_RATE]);
    cmd.arg(output.path());

    // FFmpeg 8 can end on a position slightly behind the one before: the bar never goes back.
    let furthest = Cell::new(0.0_f64);
    let (status, log) = run_killable(&mut cmd, control.timeout, control.cancelled, &|line| {
        let micros = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<u64>().ok());
        if let (Some(micros), Some(duration)) = (micros, duration) {
            let done = Duration::from_micros(micros).as_secs_f64() / duration.as_secs_f64();
            furthest.set(furthest.get().max(done.min(1.0)));
            (control.on_progress)(furthest.get());
        }
    })?;
    anyhow::ensure!(status.success(), "FFmpeg error: {}", failure_reason(&log));

    let path = output.keep().to_string_lossy().into_owned();
    tracing::info!("Video created: {path}");
    Ok(path)
}

fn sanitize_filename(filename: &str) -> String {
    let mut name: String = filename
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    while name.len() > MAX_NAME_BYTES {
        name.pop();
    }
    name
}

#[cfg(test)]
mod tests {
    use super::sanitize_filename;

    #[test]
    fn a_title_becomes_a_name_every_system_accepts() {
        assert_eq!(sanitize_filename("AC/DC: Live?\n"), "AC_DC_ Live__");
        let long = sanitize_filename(&"曲".repeat(100));
        assert!(long.len() <= 200 && long.chars().all(|c| c == '曲'), "{long}");
    }
}
