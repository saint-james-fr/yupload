use anyhow::{Context, Result};
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Set when the app quits: FFmpeg would otherwise outlive it and leave partial files.
static QUITTING: AtomicBool = AtomicBool::new(false);
static RUNNING_JOBS: AtomicUsize = AtomicUsize::new(0);

/// Creates a new Command with Windows-specific configuration to hide console windows.
/// On Windows, this prevents the "terminal opening" issue that users report during
/// FFmpeg operations (normalization, video creation, etc.).
pub fn create_hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    #[allow(unused_mut)] // mut needed for Windows-specific creation_flags() call
    #[allow(clippy::disallowed_methods)] // the one place allowed to build a Command
    let mut cmd = Command::new(program);

    // On Windows, set CREATE_NO_WINDOW flag to prevent console window from appearing
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    cmd
}

/// Work that quitting waits for: an FFmpeg run and the removal of its partial file.
pub struct Job(());

impl Job {
    pub fn start() -> Self {
        RUNNING_JOBS.fetch_add(1, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        RUNNING_JOBS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Whether such work is going on.
pub fn busy() -> bool {
    RUNNING_JOBS.load(Ordering::SeqCst) > 0
}

/// Kills every running program and waits, briefly, for the jobs to clean up after them.
pub fn stop_all() {
    QUITTING.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(2);
    while RUNNING_JOBS.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs a program to its end and returns its status and what it wrote to stderr. `on_line`
/// receives each line of its stdout. Cancelling, the timeout and quitting the app kill it.
pub fn run_killable(
    cmd: &mut Command,
    timeout: Duration,
    cancelled: &dyn Fn() -> bool,
    on_line: &dyn Fn(&str),
) -> Result<(ExitStatus, String)> {
    let stopped = || QUITTING.load(Ordering::SeqCst) || cancelled();
    if stopped() {
        anyhow::bail!("Cancelled");
    }

    // A GUI app has no console: the program must not wait on stdin.
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to run {}", cmd.get_program().to_string_lossy()))?;
    let stdout = child.stdout.take().context("stdout not captured")?;
    let mut stderr = child.stderr.take().context("stderr not captured")?;

    // Both pipes are drained on their own threads, so that neither can fill up and stall it.
    let (sender, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(std::io::Result::ok) {
            let _ = sender.send(line);
        }
    });
    let log = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });

    let started = Instant::now();
    loop {
        let stop_reason = if stopped() {
            Some("Cancelled".to_string())
        } else if started.elapsed() > timeout {
            Some(format!("FFmpeg timed out after {timeout:?}"))
        } else {
            None
        };
        if let Some(reason) = stop_reason {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!(reason);
        }
        match lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => on_line(&line),
            Err(RecvTimeoutError::Timeout) => {}
            // It closed stdout: it is exiting.
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().context("Failed to wait for the program")?;
    Ok((status, log.join().unwrap_or_default()))
}

/// The end of an FFmpeg log: the reason it failed. All of it goes to the log file.
pub fn failure_reason(log: &str) -> String {
    tracing::error!("FFmpeg failed: {log}");
    let lines: Vec<&str> = log.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    lines[lines.len().saturating_sub(2)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_shows_the_end_of_the_log_only() {
        let log = "ffmpeg version 6.0\n  configuration: --enable-gpl\n[mp3] Failed to read\na.mp3: Invalid argument\n\n";
        assert_eq!(failure_reason(log), "[mp3] Failed to read\na.mp3: Invalid argument");
        assert_eq!(failure_reason(""), "");
    }

    #[test]
    fn test_create_hidden_command() {
        // Test that the function creates a command without panicking
        let cmd = create_hidden_command("echo");
        assert_eq!(cmd.get_program(), "echo");
    }

    /// Clippy (clippy.toml) only sees the code compiled for the host, so this also reads
    /// the Windows-only blocks when tests run elsewhere.
    #[test]
    fn no_command_is_built_outside_this_module() {
        fn scan(dir: &std::path::Path, offenders: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    scan(&path, offenders);
                } else if !path.ends_with("utils/process.rs")
                    && std::fs::read_to_string(&path).unwrap().contains("Command::new(")
                {
                    offenders.push(path.display().to_string());
                }
            }
        }
        let mut offenders = Vec::new();
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut offenders);
        assert!(offenders.is_empty(), "use create_hidden_command instead: {offenders:?}");
    }
}
