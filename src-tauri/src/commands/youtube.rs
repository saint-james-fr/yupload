use crate::commands::cancel::{get_or_create_cancellation_token, get_or_create_item_cancellation_token, is_cancelled, OP_TYPE_YOUTUBE_UPLOAD};
use crate::domain::youtube_models::*;
use crate::infrastructure::youtube_client::YouTubeClient;
use crate::state::OAuthServerState;
use crate::state::{ensure_youtube_client, CancellationState, YouTubeClientState};
use crate::utils::{
    file, validate_user_path_str, validate_youtube_description, validate_youtube_tags,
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
    // Ensure client is initialized
    ensure_youtube_client(state.clone()).await?;
    oauth_server.abandon().await;

    // Get mutable access to client
    let mut client_guard = state.lock().await;
    let client = client_guard.as_mut().expect("Client should be initialized");

    match client.authenticate(app_handle.clone(), oauth_server.inner()).await {
        Ok(_) => {
            tracing::info!("YouTube authentication successful");
        }
        Err(e) => {
            tracing::error!("YouTube authentication failed: {}", e);
            return Err(format!("Failed to authenticate: {}", e));
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn check_youtube_auth(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<bool, String> {
    tracing::debug!("Checking YouTube authentication status");
    // Ensure client is initialized
    ensure_youtube_client(state.clone()).await?;

    let client = state.lock().await;
    let client = client.as_ref().expect("Client should be initialized");

    match client.check_auth_status(&app_handle).await {
        Ok(is_authenticated) => {
            tracing::debug!("YouTube authentication status: {}", is_authenticated);
            Ok(is_authenticated)
        }
        Err(e) => {
            tracing::error!("Failed to check YouTube auth status: {}", e);
            Err(format!("Failed to check auth status: {}", e))
        }
    }
}

#[tauri::command]
pub async fn list_youtube_playlists(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Vec<YouTubePlaylist>, String> {
    ensure_youtube_client(state.clone()).await?;
    let client = state.lock().await;
    let client = client.as_ref().expect("Client should be initialized");
    client
        .list_playlists(&app_handle)
        .await
        .map_err(|e| format!("Failed to list playlists: {}", e))
}

#[tauri::command]
pub async fn get_youtube_channel_url(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Option<String>, String> {
    ensure_youtube_client(state.clone()).await?;
    let client = state.lock().await;
    let client = client.as_ref().expect("Client should be initialized");
    client
        .channel_url(&app_handle)
        .await
        .map_err(|e| format!("Failed to read the channel: {}", e))
}

/// A copy of the client, so that no command waits on the lock during a transfer.
async fn youtube_client(
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<YouTubeClient, String> {
    ensure_youtube_client(state.clone()).await?;
    let client = state.lock().await;
    Ok(client.as_ref().expect("Client should be initialized").clone())
}

fn progress_payload(video_path: &str, percent: u64) -> serde_json::Value {
    serde_json::json!({
        "video_path": video_path,
        "progress": percent,
        "message": format!("Uploading… {percent}%")
    })
}

#[tauri::command]
pub async fn upload_video_to_youtube(
    request: VideoUploadRequest,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<VideoUploadResult, String> {
    tracing::info!("YouTube upload command received: '{}'", request.title);
    validate_upload(&request)?;

    let client = youtube_client(state).await?;

    // Emit progress event
    let _ = app_handle.emit(
        "youtube-upload-progress",
        serde_json::json!({
            "video_path": request.video_path,
            "progress": crate::utils::progress::INITIAL,
            "message": "Starting upload..."
        }),
    );

    let result = client
        .upload_video(&request, &app_handle, &CancellationToken::new(), |percent| {
            let payload = progress_payload(&request.video_path, percent);
            let _ = app_handle.emit("youtube-upload-progress", payload);
        })
        .await
        .map_err(|e| format!("Failed to upload video: {}", e))?;

    let _ = app_handle.emit(
        "youtube-upload-progress",
        serde_json::json!({
            "video_path": request.video_path,
            "progress": crate::utils::progress::COMPLETE,
            "message": "Upload complete!",
            "video_id": result.video_id
        }),
    );

    Ok(result)
}

#[tauri::command]
pub async fn upload_bulk_videos_to_youtube(
    request: BulkVideoUploadRequest,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<BulkVideoUploadResult, String> {
    // Validate file count limit
    if request.videos.len() > file::MAX_FILES_PER_OPERATION {
        return Err(format!(
            "Cannot upload more than {} videos at once. Please select fewer videos.",
            file::MAX_FILES_PER_OPERATION
        ));
    }

    let client = youtube_client(state).await?;

    // Get or create cancellation token for this operation
    let cancel_token = get_or_create_cancellation_token(OP_TYPE_YOUTUBE_UPLOAD, &cancellation_state).await;

    // Create per-item cancellation tokens
    let mut item_tokens = Vec::new();
    for i in 0..request.videos.len() {
        let item_id = i.to_string();
        let item_token = get_or_create_item_cancellation_token(
            OP_TYPE_YOUTUBE_UPLOAD,
            &item_id,
            &cancellation_state,
        ).await;
        item_tokens.push(item_token);
    }

    let result = upload_in_order(
        &request.videos,
        &cancel_token,
        &item_tokens,
        |index| {
            let video = &request.videos[index];
            let app = &app_handle;
            // Cancelling the whole operation cancels the item tokens too.
            client.upload_video(video, app, &item_tokens[index], move |percent| {
                let _ = app.emit("youtube-upload-progress", progress_payload(&video.video_path, percent));
            })
        },
        |event, payload| {
            let _ = app_handle.emit(event, payload);
        },
    )
    .await;

    // Clean up cancellation tokens when done
    let mut state = cancellation_state.lock().await;
    state.remove(OP_TYPE_YOUTUBE_UPLOAD);
    for i in 0..request.videos.len() {
        let item_key = format!("{}:{}", OP_TYPE_YOUTUBE_UPLOAD, i);
        state.remove(&item_key);
    }

    Ok(result)
}

fn validate_upload(video: &VideoUploadRequest) -> Result<(), String> {
    validate_youtube_title(&video.title)?;
    validate_youtube_description(&video.description)?;
    validate_youtube_tags(&video.tags)?;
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
        let cancelled = is_cancelled(cancel)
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
                    serde_json::json!({ "index": index, "success": true, "video_id": result.video_id }),
                );
                successful.push(BulkUploadedVideo { index, video: result });
            }
            Err(error) => {
                emit(
                    "youtube-upload-complete",
                    serde_json::json!({ "index": index, "success": false, "error": error }),
                );
                failed.push((video.video_path.clone(), error));
            }
        }
    }

    BulkVideoUploadResult { successful, failed }
}

#[tauri::command]
pub async fn disconnect_youtube(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<(), String> {
    tracing::info!("YouTube disconnect command received");
    // Ensure client is initialized
    ensure_youtube_client(state.clone()).await?;

    let client = state.lock().await;
    let client = client.as_ref().expect("Client should be initialized");

    match client.disconnect(&app_handle).await {
        Ok(_) => {
            tracing::info!("YouTube disconnect command completed successfully");
            Ok(())
        }
        Err(e) => {
            tracing::error!("YouTube disconnect command failed: {}", e);
            Err(format!("Failed to disconnect: {}", e))
        }
    }
}

#[tauri::command]
pub async fn check_video_processing_status(
    video_id: String,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<crate::domain::youtube_models::VideoProcessingStatusResponse, String> {
    ensure_youtube_client(state.clone()).await?;
    let client = state.lock().await;
    let client = client.as_ref().expect("Client should be initialized");
    
    client
        .check_video_processing_status(&video_id, &app_handle)
        .await
        .map_err(|e| format!("Failed to check video processing status: {}", e))
}

#[tauri::command]
pub async fn check_video_processing_statuses(
    video_ids: Vec<String>,
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, YouTubeClientState>,
) -> Result<Vec<crate::domain::youtube_models::VideoProcessingStatusResponse>, String> {
    ensure_youtube_client(state.clone()).await?;
    let client = state.lock().await;
    let client = client.as_ref().expect("Client should be initialized");

    client
        .check_video_processing_statuses(&video_ids, &app_handle)
        .await
        .map_err(|e| format!("Failed to check video processing status: {}", e))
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
