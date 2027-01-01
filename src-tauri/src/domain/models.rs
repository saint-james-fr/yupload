use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoConfig {
    pub width: u32,
    pub height: u32,
}

/// How to produce the 16:9 frame from the main image.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImageStyle {
    /// Blurred/darkened background from same image + centered square crop (current behavior).
    #[default]
    Automatic,
    /// User image scaled/cropped to fill 16:9; fit_mode controls contain vs cover.
    Fit16x9,
    /// Centered main image over a custom background (second image or predefined).
    CustomBackground,
    /// Use only the background (no centered main image).
    BackgroundOnly,
}

/// For Fit16x9: how to fit the image into 16:9.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FitMode {
    /// Letterbox/pillarbox so the whole image is visible.
    #[default]
    Contain,
    /// Crop to fill 16:9, centered.
    Cover,
}

/// Per-video image input: main image + style + optional background.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImageInput {
    /// Main/foreground image path (local file).
    #[serde(default)]
    pub image_path: Option<String>,
    /// Main/foreground image URL (when not using path).
    #[serde(default)]
    pub image_url: Option<String>,
    /// How to produce the 16:9 frame. Defaults to Automatic if absent.
    #[serde(default)]
    pub image_style: Option<ImageStyle>,
    /// For Fit16x9: contain or cover. Defaults to Contain if absent.
    #[serde(default)]
    pub fit_mode: Option<FitMode>,
    /// For CustomBackground: path to background image.
    #[serde(default)]
    pub background_path: Option<String>,
    /// For CustomBackground: URL of background image.
    #[serde(default)]
    pub background_url: Option<String>,
    /// For CustomBackground: id of predefined background.
    #[serde(default)]
    pub background_predefined_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderContents {
    pub images: Vec<FileInfo>,
    pub audios: Vec<FileInfo>,
    pub videos: Vec<FileInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkVideoRequest {
    /// One per audio file, in the same order.
    pub image_inputs: Vec<ImageInput>,
    pub audio_paths: Vec<String>,
    pub output_path: String,
    pub config: VideoConfig,
    #[serde(default)]
    pub normalize_audio: Option<bool>,
    #[serde(default)]
    pub high_pass_filter: Option<bool>,
    /// Whether to export normalized audio files to a permanent location
    #[serde(default)]
    pub export_normalized_audio: Option<bool>,
    /// Directory path where normalized audio files should be exported
    #[serde(default)]
    pub audio_export_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkVideoResult {
    /// (position in the request, video file)
    pub created: Vec<(usize, String)>,
    /// (source path, error)
    pub failed: Vec<(String, String)>,
    /// List of successfully exported normalized audio files
    pub exported_audio_files: Vec<String>,
    /// (source path, error) of normalized files that could not be exported
    pub failed_exports: Vec<(String, String)>,
}
