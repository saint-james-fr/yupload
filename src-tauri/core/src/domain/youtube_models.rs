use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoUploadRequest {
    pub video_path: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub category_id: String,
    pub privacy_status: String, // "public", "private", "unlisted"
    pub self_declared_made_for_kids: bool,
    /// Schedule publish time (ISO 8601). Only used when privacy_status is "private".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publish_at: Option<String>,
    /// If set, add the uploaded video to this playlist (playlist ID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<String>,
}

/// Playlist item returned by playlists.list (mine=true).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YouTubePlaylist {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkVideoUploadRequest {
    pub videos: Vec<VideoUploadRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoUploadResult {
    pub video_id: String,
    pub video_url: String,
    /// Published, but something the user asked for besides did not work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

impl VideoUploadResult {
    pub fn new(video_id: String) -> Self {
        Self {
            video_url: format!("https://www.youtube.com/watch?v={video_id}"),
            video_id,
            warning: None,
        }
    }
}

/// One published video of a bulk request. `index` is its position in the request,
/// since failures leave gaps in `successful`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkUploadedVideo {
    pub index: usize,
    #[serde(flatten)]
    pub video: VideoUploadResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BulkVideoUploadResult {
    pub successful: Vec<BulkUploadedVideo>,
    pub failed: Vec<(String, String)>, // (video_path, error_message)
}

/// The account must be connected again. Any other failure may pass by itself.
#[derive(Debug)]
pub struct ConnectionExpired(pub String);

impl std::fmt::Display for ConnectionExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConnectionExpired {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthToken {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<i64>, // Unix timestamp
    pub token_type: String,
}

/// Video processing status from YouTube API
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VideoProcessingStatus {
    Uploaded,
    Processing,
    Processed,
    Failed,
    Deleted,
}

/// Video processing status response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoProcessingStatusResponse {
    pub video_id: String,
    pub status: VideoProcessingStatus,
    pub failure_reason: Option<String>,
    pub checked_at: String, // ISO 8601 timestamp
}
