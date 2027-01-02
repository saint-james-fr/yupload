//! Yupload on a machine with no display: an MCP server on standard input and output.

use anyhow::{bail, Context, Result};
use rmcp::ServiceExt;
use std::path::PathBuf;
use std::sync::Arc;
use yupload_core::headless::{Engine, FileHost};
use yupload_core::infrastructure::logging::{init_logging, log_environment, logs_dir};
use yupload_core::infrastructure::OAuthCallbackServer;
use yupload_core::mcp::{Publishing, YuploadTools};
use yupload_core::state::{discogs_client, youtube_client, DiscogsClientState, YouTubeClientState};
use yupload_core::utils;

const USAGE: &str = "Usage:
  yupload-headless mcp [--publishing ask|private|allowed]   Serve MCP on standard input and output
  yupload-headless connect youtube|discogs                  Sign in to an account

Options:
  --data-dir <folder>   Where the settings, accounts and history are (default: the desktop app's)

Publishing is what agents may do. `ask`, the default, publishes nothing: there is nobody to ask.";

struct Arguments {
    command: Vec<String>,
    publishing: Option<Publishing>,
    data_dir: Option<PathBuf>,
}

fn arguments(mut given: impl Iterator<Item = String>) -> Result<Arguments> {
    let mut arguments = Arguments { command: Vec::new(), publishing: None, data_dir: None };
    while let Some(argument) = given.next() {
        match argument.as_str() {
            "--publishing" => {
                let value = given.next().context("--publishing needs a value")?;
                arguments.publishing =
                    Some(Publishing::parse(&value).with_context(|| format!("Unknown publishing setting: {value}"))?);
            }
            "--data-dir" => arguments.data_dir = Some(given.next().context("--data-dir needs a folder")?.into()),
            _ if argument.starts_with('-') => bail!("Unknown option: {argument}\n\n{USAGE}"),
            _ => arguments.command.push(argument),
        }
    }
    Ok(arguments)
}

/// A message for each request to stop: Ctrl-C, and on Unix a service manager or a closed terminal.
fn stop_signals() -> Result<tokio::sync::mpsc::Receiver<()>> {
    let (send, receive) = tokio::sync::mpsc::channel(2);
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        for kind in [SignalKind::interrupt(), SignalKind::terminate(), SignalKind::hangup()] {
            let (mut signals, send) = (signal(kind)?, send.clone());
            tokio::spawn(async move {
                while signals.recv().await.is_some() {
                    let _ = send.send(()).await;
                }
            });
        }
    }
    #[cfg(not(unix))]
    tokio::spawn(async move {
        while tokio::signal::ctrl_c().await.is_ok() {
            let _ = send.send(()).await;
        }
    });
    Ok(receive)
}

#[tokio::main]
async fn main() -> Result<()> {
    let arguments = arguments(std::env::args().skip(1))?;
    let data_dir = match arguments.data_dir {
        Some(dir) => dir,
        None => utils::file_ops::default_data_dir().context("No home folder: give --data-dir")?,
    };
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from));
    utils::set_key_dir(data_dir.clone());
    let host = Arc::new(FileHost::new(data_dir, beside));

    let command: Vec<&str> = arguments.command.iter().map(String::as_str).collect();
    match command.as_slice() {
        ["mcp"] => {
            utils::check_key()?;
            // Standard output carries the protocol: the console logs go to standard error.
            init_logging(&logs_dir(host.as_ref())?, true)?;
            log_environment(env!("YUPLOAD_VERSION"), host.as_ref());
            utils::remove_stale_temp_files();

            let mut stop = stop_signals()?;
            let engine = Engine::new(host, arguments.publishing);
            let server = YuploadTools::new(engine.services()).serve(rmcp::transport::stdio()).await?;
            tokio::select! {
                served = server.waiting() => { served?; }
                _ = stop.recv() => tracing::info!("Asked to stop"),
            }
            // The client is gone: what it started is finished first.
            tokio::select! {
                () = engine.wait_until_idle() => {}
                _ = stop.recv() => {
                    tracing::warn!("Asked to stop again: what was running is cut");
                    utils::process::stop_all();
                }
            }
            utils::remove_app_temp_dir();
            // Returning would wait for the read of standard input, which may never end.
            std::process::exit(0);
        }
        ["connect", service @ ("youtube" | "discogs")] => {
            utils::check_key()?;
            let server = OAuthCallbackServer::start()?;
            let port = server.redirect_uri().split(':').nth(2).and_then(|p| p.split('/').next()).map(String::from);
            if let Some(port) = port {
                eprintln!(
                    "If this machine is remote, first run this on your computer, and keep it running:\n\n  \
                     ssh -N -L {port}:127.0.0.1:{port} <this machine>"
                );
            }
            if *service == "youtube" {
                let client = youtube_client(&YouTubeClientState::default()).await.map_err(anyhow::Error::msg)?;
                client.authenticate(host.as_ref(), &server).await?;
            } else {
                let client = discogs_client(&DiscogsClientState::default()).await.map_err(anyhow::Error::msg)?;
                client.authenticate(host.as_ref(), &server).await?;
            }
            eprintln!("Connected.");
        }
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
    Ok(())
}
