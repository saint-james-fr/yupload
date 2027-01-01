use crate::domain::{FitMode, ImageStyle};
use crate::infrastructure::image_processor::{load_image, render_frame};
use crate::utils::{
    create_hidden_command, failure_reason, ffmpeg_path, run_killable, timeout, validate_file_size, TempFile, MAX_IMAGE_SIZE_BYTES,
};
use anyhow::{Context, Result};
use base64::{engine::general_purpose, Engine as _};
use image::{DynamicImage, ImageFormat};
use std::path::Path;

/// Draws the frame a video would have, as a data URL. `image` is a path, an HTTPS address or a
/// data URL.
pub fn generate_image_preview(
    image: &str,
    background: Option<&str>,
    style: ImageStyle,
    fit_mode: FitMode,
    width: u32,
    height: u32,
) -> Result<String> {
    validate_local_size(image)?;
    to_data_url(&render_frame(Some(image), background, style, fit_mode, width, height)?, ImageFormat::Jpeg)
}

pub fn generate_image_thumbnail(image: &str, size: u32) -> Result<String> {
    validate_local_size(image)?;
    to_data_url(&load_image(image)?.thumbnail(size, size), ImageFormat::Png)
}

fn validate_local_size(image: &str) -> Result<()> {
    if image.starts_with("data:") || image.starts_with("http://") || image.starts_with("https://") {
        return Ok(());
    }
    validate_file_size(Path::new(image), MAX_IMAGE_SIZE_BYTES).context("Input image too large")
}

fn to_data_url(image: &DynamicImage, format: ImageFormat) -> Result<String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, format)?;
    let data = general_purpose::STANDARD.encode(bytes.into_inner());
    Ok(format!("data:{};base64,{data}", format.to_mime_type()))
}

/// Generate video thumbnail using FFmpeg
pub fn generate_video_thumbnail(video_path: &str, app_handle: &tauri::AppHandle) -> Result<String> {
    let thumbnail = TempFile::new("video_thumb", "png")?;
    let mut cmd = create_hidden_command(ffmpeg_path(Some(app_handle)));
    cmd.args(["-y", "-ss", "1", "-i", video_path, "-frames:v", "1", "-vf", "scale=320:-1"]);
    cmd.arg(thumbnail.path());
    let (status, log) = run_killable(&mut cmd, timeout::VIDEO_THUMBNAIL, &|| false, &|_| {})?;
    anyhow::ensure!(status.success(), "FFmpeg error: {}", failure_reason(&log));

    let image = std::fs::read(thumbnail.path()).context("Failed to read thumbnail")?;
    Ok(format!("data:image/png;base64,{}", general_purpose::STANDARD.encode(image)))
}
