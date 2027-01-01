use std::time::Duration;

/// Timeout constants for various operations
pub mod timeout {
    use super::Duration;

    /// Image processing timeout (1 minute)
    pub const IMAGE_PROCESSING: Duration = Duration::from_secs(60);

    /// Image thumbnail generation timeout (30 seconds)
    pub const IMAGE_THUMBNAIL: Duration = Duration::from_secs(30);

    /// Video thumbnail extraction timeout (30 seconds)
    pub const VIDEO_THUMBNAIL: Duration = Duration::from_secs(30);

    /// Per FFmpeg run. Only for one that hangs: a long mix on a slow machine takes minutes.
    pub const AUDIO_NORMALIZATION: Duration = Duration::from_secs(3600);

    /// Per video. Only for an FFmpeg that hangs, as above.
    pub const VIDEO_CREATION: Duration = Duration::from_secs(3600);

    /// HTTP request timeout (30 seconds)
    pub const HTTP_REQUEST: Duration = Duration::from_secs(30);

    /// YouTube API request timeout (5 minutes for large uploads)
    pub const YOUTUBE_API: Duration = Duration::from_secs(300);

    /// OAuth token verification timeout (5 minutes)
    pub const OAUTH_VERIFICATION: Duration = Duration::from_secs(300);

    /// Discogs API request timeout (30 seconds)
    pub const DISCOGS_API: Duration = Duration::from_secs(30);
}

/// Progress percentage constants for UI updates
pub mod progress {
    /// Image processing in progress (20%)
    pub const IMAGE_PROCESSING: u8 = 20;

    /// Video encoding started (50%)
    pub const VIDEO_ENCODING: u8 = 50;

    /// Operation complete (100%)
    pub const COMPLETE: u8 = 100;
}

/// Rate limiting constants
pub mod rate_limit {
    /// Discogs counts requests over this long.
    pub const DISCOGS_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

    /// Minimum remaining requests before waiting for reset
    pub const DISCOGS_WAIT_THRESHOLD: u32 = 5;
}

/// Token expiry constants
pub mod token {
    /// Buffer time before token expiry to consider it expired (60 seconds)
    pub const EXPIRY_BUFFER_SECS: i64 = 60;
}

/// File processing constants
pub mod file {
    /// Maximum directory traversal depth
    pub const MAX_DEPTH: u32 = 10;

    /// Maximum number of files that can be processed in a single operation (videos or audio)
    /// This limit helps prevent overwhelming the system and hitting YouTube API quotas
    pub const MAX_FILES_PER_OPERATION: usize = 100;
}

/// Retry and backoff constants
pub mod retry {
    use super::Duration;

    /// Retry delay for YouTube API (1 second)
    pub const YOUTUBE_RETRY_DELAY: Duration = Duration::from_secs(1);
}

/// Main window dimensions (used when creating the app window)
pub mod window {
    /// Main window default width
    pub const MAIN_WIDTH: f64 = 1070.0;

    /// Main window default height
    pub const MAIN_HEIGHT: f64 = 670.0;
}
