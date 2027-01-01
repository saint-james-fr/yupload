use crate::utils::{create_hidden_command, ffmpeg_path, run_killable};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tracing_appender::{non_blocking, rolling};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

pub fn logs_dir(app_handle: &AppHandle) -> Result<PathBuf> {
    Ok(app_handle.path().app_data_dir().context("No application data folder")?.join("logs"))
}

/// Logs to the console and to a daily file, the last five of which are kept. `RUST_LOG` changes
/// the level.
pub fn init_logging(logs_dir: &Path) -> Result<()> {
    let file = rolling::RollingFileAppender::builder()
        .rotation(rolling::Rotation::DAILY)
        .filename_prefix("yupload")
        .filename_suffix("log")
        .max_log_files(5)
        .build(logs_dir)?;
    let (file, file_guard) = non_blocking(file);
    let (stdout, stdout_guard) = non_blocking(std::io::stdout());

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(file)
                .with_ansi(false)
                .with_thread_ids(true)
                .with_file(true)
                .with_line_number(true),
        )
        .with(tracing_subscriber::fmt::layer().with_writer(stdout).with_target(false))
        .init();

    // The guards flush the logs on drop: they live as long as the program.
    std::mem::forget((file_guard, stdout_guard));
    Ok(())
}

/// What a log needs to say about the machine. Runs programs: not for the main thread.
pub fn log_environment(app_handle: &AppHandle) {
    tracing::info!(
        "Yupload {} on {} {} ({})",
        app_handle.package_info().version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        first_line(os_version_command()).unwrap_or_else(|| "unknown version".to_string())
    );
    let path = ffmpeg_path(Some(app_handle));
    match first_line(Some((&path, &["-version"]))) {
        Some(version) => tracing::info!("{version} at {path}"),
        None => tracing::error!("FFmpeg does not run at {path}: no video can be created"),
    }
}

fn os_version_command() -> Option<(&'static str, &'static [&'static str])> {
    match std::env::consts::OS {
        "macos" => Some(("sw_vers", &["-productVersion"])),
        "windows" => Some(("cmd", &["/c", "ver"])),
        "linux" => Some(("uname", &["-sr"])),
        _ => None,
    }
}

/// The first line with text that a program prints.
fn first_line(command: Option<(&str, &[&str])>) -> Option<String> {
    let (program, args) = command?;
    let found = std::cell::RefCell::new(None);
    let keep_first = |line: &str| {
        if !line.trim().is_empty() {
            found.borrow_mut().get_or_insert_with(|| line.trim().to_string());
        }
    };
    let mut cmd = create_hidden_command(program);
    run_killable(cmd.args(args), Duration::from_secs(10), &|| false, &keep_first).ok()?;
    found.into_inner()
}

/// The log files, oldest first: their names end with the date.
pub fn log_files(logs_dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(logs_dir).into_iter().flatten().flatten();
    let mut files: Vec<_> =
        entries.map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|e| e == "log")).collect();
    files.sort();
    files
}
