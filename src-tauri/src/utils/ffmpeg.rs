use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};

const SYSTEM_FFMPEG: &str = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };

/// The FFmpeg shipped with the app, or the one in PATH when there is none (tests, and builds
/// made without the binaries).
pub fn ffmpeg_path(app_handle: Option<&AppHandle>) -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        arch => arch,
    };
    let bundled = format!("binaries/{}/{arch}/{SYSTEM_FFMPEG}", std::env::consts::OS);
    app_handle
        .and_then(|app| app.path().resolve(bundled, BaseDirectory::Resource).ok())
        .filter(|path| path.exists())
        .map_or_else(|| SYSTEM_FFMPEG.to_string(), |path| path.to_string_lossy().into_owned())
}
