use anyhow::{Context, Result};
use reqwest::blocking::Client;
use std::io::Read;
use std::path::{Component, Path};
use url::Url;

use super::MAX_IMAGE_SIZE_BYTES;

/// Refuses a path that climbs out of a folder (`a/../b`) or holds a null byte.
/// Dots inside a name are fine: `Wait...What.flac`.
pub fn validate_user_path(path: &Path) -> bool {
    !path.components().any(|part| part == Component::ParentDir)
        && !path.to_string_lossy().contains('\0')
}

/// Validate a path string and return an error if invalid
pub fn validate_user_path_str(path: &str) -> Result<(), String> {
    let path = Path::new(path);
    if !validate_user_path(path) {
        return Err("Invalid path: contains path traversal sequences or null bytes".to_string());
    }
    Ok(())
}

/// Validate an image URL to prevent security issues
///
/// According to security best practices:
/// - Only HTTPS URLs are allowed (not HTTP)
/// - Block file:// and other non-HTTP schemes
/// - Prevent SSRF attacks by validating the scheme
///
/// Returns Ok(()) if valid, Err with message if invalid
pub fn validate_image_url(url: &str) -> Result<(), String> {
    let parsed = Url::parse(url).map_err(|e| format!("Invalid URL format: {}", e))?;

    // Only HTTPS (not HTTP) - more secure
    if parsed.scheme() != "https" {
        return Err("Only HTTPS URLs are allowed for security".to_string());
    }

    Ok(())
}

/// Download an image from a URL with security limits.
/// Returns (bytes, content_type) e.g. ("image/jpeg").
fn download_image_safely_with_content_type(url: &str) -> Result<(Vec<u8>, String)> {
    validate_image_url(url).map_err(|e| anyhow::anyhow!("URL validation failed: {}", e))?;

    let client = Client::builder()
        .timeout(crate::utils::timeout::HTTP_REQUEST)
        // Also for the redirects.
        .https_only(true)
        .build()
        .context("Failed to create HTTP client")?;

    let response = client
        .get(url)
        .send()
        .context("Failed to download image")?;

    if !response.status().is_success() {
        return Err(anyhow::anyhow!(
            "HTTP error: {} - {}",
            response.status(),
            response.status().canonical_reason().unwrap_or("Unknown")
        ));
    }

    let content_type: String = response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();

    if !content_type.starts_with("image/") {
        return Err(anyhow::anyhow!(
            "URL does not point to an image. Content-Type: {:?}",
            content_type
        ));
    }

    let mut bytes = Vec::new();
    response
        .take(MAX_IMAGE_SIZE_BYTES + 1)
        .read_to_end(&mut bytes)
        .context("Failed to read image bytes")?;
    anyhow::ensure!(
        bytes.len() as u64 <= MAX_IMAGE_SIZE_BYTES,
        "Image too large (max: {} MB)",
        MAX_IMAGE_SIZE_BYTES / 1_048_576
    );

    let mime = content_type.split(';').next().unwrap_or("image/jpeg").trim();
    Ok((bytes, mime.to_string()))
}

/// Download an image from a URL with security limits (HTTPS, timeout, size limit, Content-Type check).
/// Returns the image bytes if successful.
pub fn download_image_safely(url: &str) -> Result<Vec<u8>> {
    download_image_safely_with_content_type(url).map(|(bytes, _)| bytes)
}

/// Download an image from a URL and return it as a data URL for use in the frontend (avoids CORS).
pub fn fetch_image_as_data_url(url: &str) -> Result<String> {
    use base64::{engine::general_purpose, Engine as _};
    let (bytes, mime) = download_image_safely_with_content_type(url)?;
    let b64 = general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{};base64,{}", mime, b64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_in_a_name_are_allowed_and_climbing_out_is_not() {
        for fine in ["/m/Wait...What.flac", "/m/S.O.S..mp4", "/m/..hidden/a.wav"] {
            assert!(validate_user_path(Path::new(fine)), "{fine}");
        }
        for refused in ["/m/../etc/passwd", "../a.wav", "/m/a\0.wav"] {
            assert!(!validate_user_path(Path::new(refused)), "{refused}");
        }
    }

    #[test]
    fn only_https_images_are_fetched() {
        assert!(validate_image_url("https://example.com/a.jpg").is_ok());
        for refused in ["http://example.com/a.jpg", "file:///etc/passwd", "a.jpg"] {
            assert!(validate_image_url(refused).is_err(), "{refused}");
        }
    }
}
