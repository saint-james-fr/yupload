use anyhow::Result;

/// Runs work that blocks (decoding, FFmpeg) away from the async threads.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T, String> {
    let result = tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())?;
    result.map_err(|e| format!("{e:#}"))
}
