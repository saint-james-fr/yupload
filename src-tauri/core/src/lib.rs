//! Yupload without a window: FFmpeg, YouTube, Discogs, images and storage.

pub mod config;
pub mod domain;
pub mod host;
pub mod infrastructure;
pub mod use_cases;
pub mod utils;

pub use host::Host;
