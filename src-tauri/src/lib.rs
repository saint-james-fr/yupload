pub mod commands;
pub mod host;
pub mod mcp;
pub mod state;

use host::TauriHost;
use infrastructure::store::{DISCOGS_TOKEN_KEY, YOUTUBE_TOKEN_KEY};
pub use yupload_core::{config, domain, infrastructure, preferences, use_cases, utils};

use infrastructure::logging::{init_logging, log_environment, logs_dir};
use infrastructure::OAuthCallbackServer;
use state::{CancellationState, DiscogsClientState, YouTubeClientState};
use std::sync::Arc;
#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_store::StoreExt;

/// Moves tokens saved by older versions under the keychain key.
fn upgrade_stored_tokens(app: &tauri::AppHandle) {
    let Ok(store) = app.store(infrastructure::store::STORE_FILE) else {
        return;
    };
    for key in [YOUTUBE_TOKEN_KEY, DISCOGS_TOKEN_KEY, mcp::STORE_TOKEN] {
        if let Some(upgraded) = store.get(key).and_then(|value| utils::upgrade_token(&value)) {
            store.set(key, serde_json::Value::String(upgraded));
            if let Err(e) = store.save() {
                tracing::warn!("Failed to save the upgraded token: {}", e);
            }
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Set up panic hook to log panics before the app crashes
    std::panic::set_hook(Box::new(|panic_info| {
        let location = panic_info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "unknown".to_string());
        let message = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Unknown panic".to_string()
        };
        
        // Use eprintln as a fallback since tracing might not be initialized yet
        eprintln!("PANIC: {} at {}", message, location);
        
        // Try to log with tracing if available
        tracing::error!("Application panic: {} at {}", message, location);
    }));

    // Load environment variables from .env file (if it exists)
    // This is optional - environment variables can also be set system-wide
    let _ = dotenvy::dotenv();

    let oauth_server = Arc::new(OAuthCallbackServer::start().expect("Failed to start OAuth callback server"));

    tauri::Builder::default()
        // First, as its documentation asks. A second copy would load the store and write its own
        // version back on exit; the sign-in page opens one on Windows and Linux.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_deep_link::init())
        .manage(YouTubeClientState::default())
        .manage(DiscogsClientState::default())
        .manage(oauth_server)
        .manage(CancellationState::default())
        .manage(mcp::McpState::default())
        .manage(mcp::Bridge::default())
        .setup(|app| {
            if let Err(e) = logs_dir(&TauriHost(app.handle().clone())).and_then(|dir| init_logging(&dir, false)) {
                eprintln!("Failed to initialize logging: {e:#}");
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                log_environment(env!("CARGO_PKG_VERSION"), &TauriHost(handle));
                utils::remove_stale_temp_files();
            });

            // Off the main thread: the keychain may ask the user for permission.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || upgrade_stored_tokens(&handle));
            tauri::async_runtime::spawn(mcp::start_if_enabled(app.handle().clone()));

            use utils::window::{MAIN_HEIGHT, MAIN_WIDTH};
            // Create main window from Rust for macOS transparent titlebar + custom background
            // See: https://v2.tauri.app/learn/window-customization/#macos-transparent-titlebar-with-custom-window-background-color
            let win_builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("Yupload")
                .inner_size(MAIN_WIDTH, MAIN_HEIGHT)
                .min_inner_size(MAIN_WIDTH, MAIN_HEIGHT)
                .resizable(false)
                // Batches run in the window, also those of an agent: macOS would freeze them when nobody sees it.
                .background_throttling(BackgroundThrottlingPolicy::Disabled);

            #[cfg(target_os = "macos")]
            let win_builder = win_builder.title_bar_style(TitleBarStyle::Transparent);

            // Only macOS changes the window afterwards.
            #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
            let window = win_builder.build()?;

            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::{NSColor, NSWindow};

                let ptr = window.ns_window()?;
                unsafe {
                    let ns_window: &NSWindow = &*ptr.cast();
                    let bg_color =
                        NSColor::colorWithDeviceRed_green_blue_alpha(20.0 / 255.0, 20.0 / 255.0, 20.0 / 255.0, 1.0);
                    ns_window.setBackgroundColor(Some(&bg_color));
                }
            }

            // On Linux/Windows, register deep-link schemes at runtime so they work in dev
            // and when the app is not installed (e.g. AppImage). macOS requires config-only.
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let _ = app.deep_link().register_all();
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // File commands
            commands::list_folder_contents,
            commands::fetch_image_as_data_url,
            commands::get_temp_dir,
            commands::cleanup_temp_videos,
            // Audio commands
            commands::get_audio_metadata,
            commands::normalize_audio_files_standalone,
            // Video commands
            commands::create_bulk_videos,
            commands::generate_image_preview,
            commands::generate_image_thumbnail,
            commands::list_predefined_backgrounds,
            commands::list_user_backgrounds,
            commands::save_predefined_background,
            commands::generate_video_thumbnail,
            // YouTube commands
            commands::authenticate_youtube,
            commands::check_youtube_auth,
            commands::list_youtube_playlists,
            commands::get_youtube_channel_url,
            commands::upload_bulk_videos_to_youtube,
            commands::disconnect_youtube,
            commands::check_video_processing_statuses,
            // Discogs commands
            commands::authenticate_discogs,
            commands::check_discogs_auth,
            commands::search_discogs_releases,
            commands::get_discogs_release,
            commands::list_discogs_lists,
            commands::get_discogs_list,
            commands::disconnect_discogs,
            // Store commands
            commands::get_app_preferences,
            commands::set_app_preferences,
            commands::save_upload_history,
            commands::get_upload_history,
            commands::clear_all_data,
            // Cancel commands
            commands::cancel_operation,
            commands::cancel_item,
            // System commands
            commands::export_logs,
            // Agent access
            mcp::get_mcp_status,
            mcp::set_mcp_enabled,
            mcp::reset_mcp_token,
            mcp::set_mcp_publishing,
            mcp::mcp_reply
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // Cmd+Q closes the app without closing its window first.
            if let RunEvent::Exit = event {
                utils::process::stop_all();
                utils::remove_app_temp_dir();
            }
        });
}
