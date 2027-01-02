use crate::Host;

const SYSTEM_FFMPEG: &str = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };

/// The FFmpeg shipped with the app, or the one in PATH when there is none (tests, and builds
/// made without the binaries).
pub fn ffmpeg_path(host: Option<&dyn Host>) -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        arch => arch,
    };
    let bundled = format!("binaries/{}/{arch}/{SYSTEM_FFMPEG}", std::env::consts::OS);
    host.and_then(Host::resource_dir)
        .map(|dir| dir.join(bundled))
        .filter(|path| path.exists())
        .map_or_else(|| SYSTEM_FFMPEG.to_string(), |path| path.to_string_lossy().into_owned())
}
