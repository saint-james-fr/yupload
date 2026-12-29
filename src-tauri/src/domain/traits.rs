use crate::domain::{ImageStyle, ProcessOptions, VideoRequest};
use anyhow::Result;
use std::time::Duration;

pub trait ImageProcessor: Send + Sync {
    fn process_image_for_youtube(
        &self,
        input_path: &str,
        output_path: &str,
        width: u32,
        height: u32,
    ) -> Result<()>;

    fn download_and_process_image(
        &self,
        url: &str,
        output_path: &str,
        width: u32,
        height: u32,
    ) -> Result<()>;

    /// Process main image for video with style and options (fit mode, custom background).
    /// main_path or main_url must be set; background_path/background_url used for CustomBackground.
    #[allow(clippy::too_many_arguments)]
    fn process_for_video(
        &self,
        main_path: Option<&str>,
        main_url: Option<&str>,
        style: ImageStyle,
        options: &ProcessOptions,
        output_path: &str,
        width: u32,
        height: u32,
    ) -> Result<()>;
}

/// How the caller follows and stops a running encode.
pub struct EncodeControl<'a> {
    /// Polled while FFmpeg runs; `true` kills it.
    pub cancelled: &'a dyn Fn() -> bool,
    /// Share of the audio already encoded, from 0.0 to 1.0.
    pub on_progress: &'a dyn Fn(f64),
    pub timeout: Duration,
}

pub trait VideoCreator: Send + Sync {
    fn create_video(
        &self,
        request: &VideoRequest,
        app_handle: Option<&tauri::AppHandle>,
        max_threads: Option<usize>,
        control: EncodeControl,
    ) -> Result<String>;
}

pub trait FileHandler: Send + Sync {
    fn get_audio_title(&self, audio_path: &str) -> Result<String>;
    fn get_audio_metadata(&self, audio_path: &str) -> Result<crate::infrastructure::audio_metadata::AudioMetadata>;
    fn list_folder_contents(&self, folder_path: &str) -> Result<crate::domain::FolderContents>;
}
