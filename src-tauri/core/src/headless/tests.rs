use super::*;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yupload-headless-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn engine(dir: &Path, publishing: Option<Publishing>) -> Engine {
    Engine::new(Arc::new(FileHost::new(dir.to_path_buf(), None)), publishing)
}

/// A draft, as `create_batch` leaves it: creating one needs a connected account.
fn draft(engine: &Engine, privacy: &str) -> u64 {
    let mut track = Track::new("/videos/a.mp4", None, &AppPreferences::default());
    track.privacy = privacy.to_string();
    let mut shelf = engine.shelf();
    shelf.next += 1;
    let id = shelf.next;
    shelf.batches.push(Batch {
        id,
        kind: Kind::Video,
        state: State::Draft,
        phase: None,
        options: Options::default(),
        tracks: vec![track],
        error: None,
        success: None,
        cancelled: false,
        run: Vec::new(),
    });
    id
}

#[tokio::test]
async fn nothing_is_published_without_the_users_say() {
    let dir = folder();
    let engine_of = |publishing| engine(&dir, publishing);

    let asking = engine_of(None);
    let id = draft(&asking, "private");
    let refused = asking.answer("start_batch", json!({ "batch_id": id })).await.unwrap_err();
    assert!(refused.contains("--publishing"), "{refused}");
    assert_eq!(asking.answer("get_batch", json!({ "batch_id": id })).await.unwrap()["state"], "draft");

    let private = engine_of(Some(Publishing::Private));
    let id = draft(&private, "public");
    assert!(private.start(id).unwrap_err().contains("private"));

    // An agent cannot change the setting through the preferences.
    asking.answer("update_preferences", json!({ "mcp_publishing": "allowed" })).await.unwrap();
    assert_eq!(asking.publishing(), Publishing::Ask);
    asking.0.host.set(STORE_PUBLISHING, json!("private")).unwrap();
    assert_eq!(asking.publishing(), Publishing::Private);
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn a_batch_that_cannot_upload_ends_and_says_why() {
    let dir = folder();
    let engine = engine(&dir, Some(Publishing::Allowed));
    let id = draft(&engine, "private");

    // No account here: the upload fails, and the queue goes on.
    assert_eq!(engine.start(id).unwrap()["state"], "queued");
    assert!(engine.start(id).is_err());
    engine.wait_until_idle().await;

    let batch = engine.answer("get_batch", json!({ "batch_id": id })).await.unwrap();
    assert_eq!(batch["state"], "done");
    assert!(batch["error"].as_str().unwrap().starts_with("Uploaded 0 video(s), 1 not published"), "{batch}");
    assert_eq!(preferences::history(engine.0.host.as_ref()).unwrap(), Vec::<Value>::new());
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn a_draft_is_discarded_and_an_upload_is_written_once() {
    let dir = folder();
    let engine = engine(&dir, None);
    let id = draft(&engine, "private");

    let discarded = engine.answer("cancel_batch", json!({ "batch_id": id, "track": null })).await.unwrap();
    assert_eq!(discarded["discarded"], true);
    assert_eq!(engine.answer("list_batches", json!({})).await.unwrap(), json!([]));

    let entry = json!({ "youtubeVideoId": "v1" });
    engine.record(entry.clone()).unwrap();
    engine.record(entry).unwrap();
    assert_eq!(preferences::history(engine.0.host.as_ref()).unwrap().len(), 1);
    std::fs::remove_dir_all(dir).ok();
}
