//! Yupload without a window: FFmpeg, YouTube, Discogs, images and storage.

pub mod config;
pub mod domain;
pub mod headless;
pub mod host;
pub mod infrastructure;
pub mod mcp;
pub mod preferences;
pub mod state;
pub mod use_cases;
pub mod utils;

pub use host::Host;

/// The version of the app this core ships with, from the `VERSION` file.
pub const VERSION: &str = env!("YUPLOAD_VERSION");
