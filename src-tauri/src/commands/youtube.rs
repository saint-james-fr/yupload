use crate::commands::cancel::OP_TYPE_YOUTUBE_UPLOAD;
use crate::domain::youtube_models::*;
use crate::state::{youtube_client, CancellationState, OAuthServerState, YouTubeClientState};
use crate::utils::{
    file, validate_publish_date, validate_user_path_str, validate_youtube_description, validate_youtube_tags,
    validate_youtube_title,
};
use tauri::Emitter;
use tokio_util::sync::CancellationToken;

#[tauri::command]
pub async fn authenticate_youtube(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
    oauth_server: tauri::State<'_, OAuthServerState>,
) -> Result<(), String> {
    let client = youtube_client(&state).await?;
    client.authenticate(&app_handle, &oauth_server).await.map_err(|e| {
        tracing::error!("YouTube authentication failed: {e:#}");
        format!("Failed to authenticate: {e}")
    })
}

#[tauri::command]
pub async fn check_youtube_auth(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<bool, String> {
    let authenticated = youtube_client(&state).await?.check_auth_status(&app_handle).await;
    authenticated.map_err(|e| format!("Failed to check auth status: {e}"))
}

#[tauri::command]
pub async fn list_youtube_playlists(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Vec<YouTubePlaylist>, String> {
    let playlists = youtube_client(&state).await?.list_playlists(&app_handle).await;
    playlists.map_err(|e| format!("Failed to list playlists: {e}"))
}

#[tauri::command]
pub async fn get_youtube_channel_url(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Option<String>, String> {
    let url = youtube_client(&state).await?.channel_url(&app_handle).await;
    url.map_err(|e| format!("Failed to read the channel: {e}"))
}

#[tauri::command]
pub async fn disconnect_youtube(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<(), String> {
    let disconnected = youtube_client(&state).await?.disconnect(&app_handle);
    disconnected.map_err(|e| format!("Failed to disconnect: {e}"))
}

#[tauri::command]
pub async fn check_video_processing_status(
    video_id: String,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<VideoProcessingStatusResponse, String> {
    let mut statuses = check_video_processing_statuses(vec![video_id], app_handle, state).await?;
    statuses.pop().ok_or_else(|| "No status returned for the video".to_string())
}

#[tauri::command]
pub async fn check_video_processing_statuses(
    video_ids: Vec<String>,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Vec<VideoProcessingStatusResponse>, String> {
    let statuses = youtube_client(&state).await?.check_video_processing_statuses(&video_ids, &app_handle).await;
    statuses.map_err(|e| format!("Failed to check video processing status: {e}"))
}

#[tauri::command]
pub async fn upload_bulk_videos_to_youtube(
    request: BulkVideoUploadRequest,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<BulkVideoUploadResult, String> {
    let videos = &request.videos;
    if videos.len() > file::MAX_FILES_PER_OPERATION {
        return Err(format!(
            "Cannot upload more than {} videos at once. Please select fewer videos.",
            file::MAX_FILES_PER_OPERATION
        ));
    }

    // First of all, so that a Cancel pressed right after the start finds something to cancel.
    let (cancel, item_cancels) =
        cancellation_state.lock().await.begin(OP_TYPE_YOUTUBE_UPLOAD, videos.len())?;
    let app = &app_handle;
    let result = match youtube_client(&state).await {
        Ok(client) => {
            let upload = |index: usize| {
                let (client, video) = (&client, &videos[index]);
                client.upload_video(video, app, &item_cancels[index], move |percent| {
                    let _ = app.emit("youtube-upload-progress", progress_payload(&video.video_path, percent));
                })
            };
            let emit = |event: &str, payload| {
                let _ = app.emit(event, payload);
            };
            Ok(upload_in_order(videos, &cancel, &item_cancels, upload, emit).await)
        }
        Err(e) => Err(e),
    };
    cancellation_state.lock().await.end(OP_TYPE_YOUTUBE_UPLOAD);
    result
}

fn progress_payload(video_path: &str, percent: u64) -> serde_json::Value {
    serde_json::json!({
        "video_path": video_path,
        "progress": percent,
        "message": format!("Uploading… {percent}%")
    })
}

fn validate_upload(video: &VideoUploadRequest) -> Result<(), String> {
    validate_youtube_title(&video.title)?;
    validate_youtube_description(&video.description)?;
    validate_youtube_tags(&video.tags)?;
    if let (Some(date), "private") = (video.publish_at.as_deref(), video.privacy_status.as_str()) {
        if !date.is_empty() {
            validate_publish_date(date)?;
        }
    }
    validate_user_path_str(&video.video_path)
}

/// Uploads one video at a time, skipping those cancelled before their turn.
/// An invalid video fails on its own: the rest of the batch is still sent.
/// Always returns what was actually published, so the caller can record it.
async fn upload_in_order<Fut>(
    videos: &[VideoUploadRequest],
    cancel: &CancellationToken,
    item_tokens: &[CancellationToken],
    mut upload: impl FnMut(usize) -> Fut,
    emit: impl Fn(&str, serde_json::Value),
) -> BulkVideoUploadResult
where
    Fut: std::future::Future<Output = anyhow::Result<VideoUploadResult>>,
{
    let mut successful = Vec::new();
    let mut failed = Vec::new();

    for (index, video) in videos.iter().enumerate() {
        let cancelled = cancel.is_cancelled()
            || item_tokens.get(index).is_some_and(CancellationToken::is_cancelled);
        let outcome = if cancelled {
            Err("Cancelled".to_string())
        } else if let Err(invalid) = validate_upload(video) {
            Err(invalid)
        } else {
            emit(
                "youtube-upload-start",
                serde_json::json!({
                    "index": index,
                    "video_path": video.video_path,
                    "title": video.title
                }),
            );
            upload(index).await.map_err(|e| e.to_string())
        };

        match outcome {
            Ok(result) => {
                emit(
                    "youtube-upload-complete",
                    serde_json::json!({
                        "index": index,
                        "video_path": video.video_path,
                        "success": true,
                        "video_id": result.video_id,
                        "warning": result.warning
                    }),
                );
                successful.push(BulkUploadedVideo { index, video: result });
            }
            Err(error) => {
                emit(
                    "youtube-upload-complete",
                    serde_json::json!({
                        "index": index,
                        "video_path": video.video_path,
                        "success": false,
                        "error": error
                    }),
                );
                failed.push((video.video_path.clone(), error));
            }
        }
    }

    BulkVideoUploadResult { successful, failed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn videos(count: usize) -> Vec<VideoUploadRequest> {
        (0..count)
            .map(|i| VideoUploadRequest {
                video_path: format!("/tmp/{i}.mp4"),
                title: format!("Track {i}"),
                description: String::new(),
                tags: vec![],
                category_id: "10".into(),
                privacy_status: "private".into(),
                self_declared_made_for_kids: false,
                publish_at: None,
                playlist_id: None,
            })
            .collect()
    }

    #[tokio::test]
    async fn cancel_keeps_what_was_published_and_uploads_nothing_else() {
        let cancel = CancellationToken::new();
        let started = RefCell::new(Vec::new());
        let result = upload_in_order(
            &videos(3),
            &cancel,
            &[],
            |index| {
                started.borrow_mut().push(index);
                // The user presses Cancel while the first video is being sent.
                cancel.cancel();
                async move { Ok(VideoUploadResult::new(format!("id{index}"))) }
            },
            |_, _| {},
        )
        .await;

        assert_eq!(*started.borrow(), vec![0]);
        assert_eq!(result.successful.len(), 1);
        assert_eq!(result.failed.len(), 2);
    }

    #[tokio::test]
    async fn a_cancelled_item_is_skipped_and_the_others_are_sent() {
        let items: Vec<_> = (0..3).map(|_| CancellationToken::new()).collect();
        items[1].cancel();
        let started = RefCell::new(Vec::new());
        let result = upload_in_order(
            &videos(3),
            &CancellationToken::new(),
            &items,
            |index| {
                started.borrow_mut().push(index);
                async move { Ok(VideoUploadResult::new(format!("id{index}"))) }
            },
            |_, _| {},
        )
        .await;

        assert_eq!(*started.borrow(), vec![0, 2]);
        assert_eq!(result.failed, vec![("/tmp/1.mp4".to_string(), "Cancelled".to_string())]);
    }

    #[tokio::test]
    async fn each_success_says_which_request_it_answers() {
        let result = upload_in_order(
            &videos(3),
            &CancellationToken::new(),
            &[],
            |index| async move {
                anyhow::ensure!(index != 0, "quota exceeded");
                Ok(VideoUploadResult::new(format!("id{index}")))
            },
            |_, _| {},
        )
        .await;

        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["successful"][0]["index"], 1);
        assert_eq!(json["successful"][0]["video_id"], "id1");
        assert_eq!(json["successful"][1]["index"], 2);
    }

    #[tokio::test]
    async fn an_invalid_video_does_not_reject_the_batch() {
        let mut batch = videos(3);
        batch[1].title = "é".repeat(101);
        let result = upload_in_order(
            &batch,
            &CancellationToken::new(),
            &[],
            |index| async move { Ok(VideoUploadResult::new(format!("id{index}"))) },
            |_, _| {},
        )
        .await;

        assert_eq!(result.successful.iter().map(|u| u.index).collect::<Vec<_>>(), vec![0, 2]);
        assert_eq!(
            result.failed,
            vec![("/tmp/1.mp4".to_string(), "Title cannot exceed 100 characters".to_string())]
        );
    }
}
