//! The batches of a server with no window: what [`Batches`] asks, done here.

pub mod batch;
mod host;

pub use host::FileHost;

use crate::mcp::{merged_preferences, BatchUpdate as Update, Batches, Publishing, Reply, Services, STORE_PUBLISHING};
use crate::preferences::{self, AppPreferences};
use crate::state::{youtube_client, CancellationState, DiscogsClientState, YouTubeClientState};
use crate::use_cases::{accounts, jobs, upload::upload_videos};
use crate::utils::cancellations::{OP_TYPE_BULK_VIDEO_CREATION, OP_TYPE_YOUTUBE_UPLOAD};
use crate::utils::{create_app_temp_dir, file, process, validate_user_path_str, Job};
use crate::domain::youtube_models::BulkVideoUploadRequest;
use crate::domain::{BulkVideoRequest, VideoConfig};
use crate::infrastructure::audio_metadata::AudioMetadata;
use crate::Host;
use batch::{kind_of, share_album_images, Kind, Track};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::watch;

/// Nobody can be asked here: `Ask` publishes nothing.
fn allowed(publishing: Publishing, tracks: &[Track]) -> Result<(), String> {
    match publishing {
        Publishing::Ask => Err("Nobody can approve a publication on this server. The user must restart it with \
                                --publishing private or --publishing allowed"
            .to_string()),
        Publishing::Private
            if tracks.iter().any(|t| !["private", "draft"].contains(&t.privacy.as_str()) || t.publish_at.is_some()) =>
        {
            Err("The user only lets agents publish private videos, with no schedule".to_string())
        }
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Draft,
    Queued,
    Running,
    Done,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Options {
    normalize_audio: bool,
    high_pass_filter: bool,
    /// Where the videos are also kept.
    save_videos_to: Option<String>,
}

struct Batch {
    id: u64,
    kind: Kind,
    state: State,
    phase: Option<&'static str>,
    options: Options,
    tracks: Vec<Track>,
    error: Option<String>,
    success: Option<String>,
    cancelled: bool,
    /// What went wrong in the run without stopping it.
    warnings: Vec<String>,
    /// The tracks of the run, in the order of the request in progress.
    run: Vec<usize>,
}

impl Batch {
    fn read(&self) -> Value {
        let mut state = json!({
            "batch_id": self.id,
            "state": self.state.name(),
            "awaiting_approval": false,
            "phase": self.phase,
            "kind": match self.kind { Kind::Audio => "audio", Kind::Video => "video" },
            "error": self.error,
            "success": self.success,
            "tracks": self.tracks.iter().map(|t| t.state(self.kind)).collect::<Vec<_>>(),
        });
        if self.kind == Kind::Audio {
            state["options"] = json!({
                "normalize_audio": self.options.normalize_audio,
                "high_pass_filter": self.options.high_pass_filter,
                "save_videos_to": self.options.save_videos_to,
            });
        }
        state
    }
}

#[derive(Default)]
struct Shelf {
    next: u64,
    batches: Vec<Batch>,
    /// Batches waiting their turn, and whether someone is going through them.
    queue: Vec<u64>,
    working: bool,
}

struct Inner {
    host: Arc<dyn Host>,
    youtube: YouTubeClientState,
    discogs: DiscogsClientState,
    cancellations: CancellationState,
    /// Given on the command line; else the setting saved in the store.
    publishing: Option<Publishing>,
    shelf: Mutex<Shelf>,
    idle: watch::Sender<bool>,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

impl Engine {
    pub fn new(host: Arc<dyn Host>, publishing: Option<Publishing>) -> Self {
        Self(Arc::new(Inner {
            host,
            youtube: YouTubeClientState::default(),
            discogs: DiscogsClientState::default(),
            cancellations: CancellationState::default(),
            publishing,
            shelf: Mutex::default(),
            idle: watch::Sender::new(true),
        }))
    }

    /// What the agent's tools work with.
    pub fn services(&self) -> Services {
        Services {
            host: self.0.host.clone(),
            youtube: self.0.youtube.clone(),
            discogs: self.0.discogs.clone(),
            cancellations: self.0.cancellations.clone(),
            batches: Arc::new(self.clone()),
        }
    }

    /// Returns once no batch is running or queued, and no file is being written.
    pub async fn wait_until_idle(&self) {
        let _ = self.0.idle.subscribe().wait_for(|idle| *idle).await;
        while process::busy() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.0.shelf.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn with<T>(&self, id: u64, work: impl FnOnce(&mut Batch) -> Result<T, String>) -> Result<T, String> {
        let mut shelf = self.shelf();
        let batch = shelf.batches.iter_mut().find(|b| b.id == id);
        work(batch.ok_or("No such batch. Look in get_history before you publish anything again.")?)
    }

    fn preferences(&self) -> Result<AppPreferences, String> {
        preferences::load(self.0.host.as_ref())
    }

    fn publishing(&self) -> Publishing {
        let stored = || self.0.host.get(STORE_PUBLISHING).ok().flatten();
        self.0
            .publishing
            .or_else(|| stored().and_then(|v| v.as_str().and_then(Publishing::parse)))
            .unwrap_or_default()
    }

    async fn create(&self, files: Vec<String>) -> Result<Value, String> {
        let kind = kind_of(&files)?;
        let mut paths: Vec<String> = Vec::new();
        for file in files {
            validate_user_path_str(&file)?;
            if !Path::new(&file).is_file() {
                return Err(format!("No such file: {file}"));
            }
            if !paths.contains(&file) {
                paths.push(file);
            }
        }
        if paths.len() > file::MAX_FILES_PER_OPERATION {
            return Err(format!("A batch holds at most {} files", file::MAX_FILES_PER_OPERATION));
        }
        if !accounts::youtube_connected(&self.0.youtube, self.0.host.as_ref()).await.unwrap_or(false) {
            return Err("YouTube is not connected: the user must run `yupload-headless connect youtube`".into());
        }
        let prefs = self.preferences()?;
        let reading = (paths.clone(), prefs.clone());
        let tracks = tokio::task::spawn_blocking(move || {
            let (paths, prefs) = reading;
            let mut albums = Vec::new();
            let mut tracks: Vec<Track> = paths
                .iter()
                .map(|path| {
                    let tags = (kind == Kind::Audio).then(|| AudioMetadata::from_file(path).ok()).flatten();
                    albums.push(tags.as_ref().and_then(|t| t.album.clone()));
                    Track::new(path, tags.as_ref(), &prefs)
                })
                .collect();
            share_album_images(&mut tracks, &albums);
            tracks
        })
        .await
        .map_err(|e| e.to_string())?;

        let saved = prefs.preferred_video_output_path.or(prefs.last_video_output).filter(|p| !p.is_empty());
        let options = Options {
            normalize_audio: prefs.default_normalize_for_creation.unwrap_or(false),
            high_pass_filter: prefs.default_high_pass_when_normalizing.unwrap_or(false),
            save_videos_to: saved.filter(|_| prefs.default_save_videos_locally.unwrap_or(false)),
        };
        let mut shelf = self.shelf();
        shelf.next += 1;
        let batch = Batch {
            id: shelf.next,
            kind,
            state: State::Draft,
            phase: None,
            options,
            tracks,
            error: None,
            success: None,
            cancelled: false,
            warnings: Vec::new(),
            run: Vec::new(),
        };
        let read = batch.read();
        shelf.batches.push(batch);
        Ok(read)
    }

    async fn update(&self, id: u64, update: Update) -> Result<Value, String> {
        let release = match update.discogs_release_id {
            Some(release_id) => Some(accounts::release(release_id, &self.0.discogs, self.0.host.as_ref()).await?),
            None => None,
        };
        let prefs = self.preferences()?;
        self.with(id, |batch| {
            if batch.state != State::Draft {
                return Err(format!("This batch is {}: it can no longer be changed", batch.state.name()));
            }
            update.apply(&mut batch.tracks, batch.kind, release.as_ref(), &prefs)?;
            if let Some(normalize) = update.normalize_audio {
                batch.options.normalize_audio = normalize;
            }
            if let Some(high_pass) = update.high_pass_filter {
                batch.options.high_pass_filter = high_pass;
            }
            if let Some(folder) = &update.save_videos_to {
                batch.options.save_videos_to = Some(folder.clone()).filter(|f| !f.is_empty());
            }
            Ok(batch.read())
        })
    }

    fn start(&self, id: u64) -> Result<Value, String> {
        let publishing = self.publishing();
        let (read, work) = {
            let mut shelf = self.shelf();
            let batch = shelf.batches.iter_mut().find(|b| b.id == id).ok_or("No such batch")?;
            if batch.state != State::Draft {
                return Err(format!("This batch is already {}", batch.state.name()));
            }
            let kind = batch.kind;
            let unready: Vec<String> = batch
                .tracks
                .iter()
                .filter_map(|t| {
                    let missing = (kind == Kind::Audio && !t.has_image()).then(|| "No image".to_string());
                    missing.or_else(|| t.problem()).map(|why| format!("{}: {why}", t.path))
                })
                .collect();
            if !unready.is_empty() {
                return Err(format!("Not ready. {}", unready.join("; ")));
            }
            allowed(publishing, &batch.tracks)?;
            batch.state = State::Queued;
            let read = batch.read();
            shelf.queue.push(id);
            let work = !std::mem::replace(&mut shelf.working, true);
            (read, work)
        };
        if work {
            self.0.idle.send_replace(false);
            tokio::spawn(self.clone().work());
        }
        Ok(read)
    }

    /// Runs the queued batches, one at a time.
    async fn work(self) {
        loop {
            let id = {
                let mut shelf = self.shelf();
                if shelf.queue.is_empty() {
                    shelf.working = false;
                    // Under the lock: a start that follows sets it back after this.
                    self.0.idle.send_replace(true);
                    return;
                }
                shelf.queue.remove(0)
            };
            // Its own task: a panic must not leave the queue stuck.
            if let Err(e) = tokio::spawn(self.clone().run(id)).await {
                tracing::error!("A run stopped unexpectedly: {e}");
                self.end(id, Some("The run stopped unexpectedly: see the logs".to_string()));
            }
        }
    }

    async fn run(self, id: u64) {
        let _running = Job::start();
        let started = self.with(id, |batch| {
            batch.state = State::Running;
            batch.run = (0..batch.tracks.len()).collect();
            for track in &mut batch.tracks {
                (track.status, track.message) = (Some("pending"), "Waiting...".to_string());
            }
            Ok((batch.kind, batch.options.clone(), batch.tracks.clone()))
        });
        let Ok((kind, options, tracks)) = started else { return };
        // The videos nobody asked to keep are made aside, and removed however the run ends.
        let scratch = match (kind, &options.save_videos_to) {
            (Kind::Audio, None) => match create_app_temp_dir() {
                Ok(dir) => Some(dir.join(uuid::Uuid::new_v4().to_string())),
                Err(e) => return self.end(id, Some(format!("Failed to create temp directory: {e}"))),
            },
            _ => None,
        };
        let error = self.publish(id, kind, &options, &tracks, scratch.as_deref()).await.err();
        if let Some(Err(e)) = scratch.map(std::fs::remove_dir_all) {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("Failed to remove the temporary videos: {e}");
            }
        }
        self.end(id, error);
    }

    async fn publish(
        &self,
        id: u64,
        kind: Kind,
        options: &Options,
        tracks: &[Track],
        scratch: Option<&Path>,
    ) -> Result<(), String> {
        let host: Arc<dyn Host> = Arc::new(RunHost { engine: self.clone(), id });
        let videos = match kind {
            Kind::Video => tracks.iter().map(|t| Some(PathBuf::from(&t.path))).collect(),
            Kind::Audio => self.encode(id, options, tracks, scratch, host.clone()).await?,
        };
        self.upload(id, tracks, &videos, host.as_ref()).await
    }

    /// One video per track, `None` for those that could not be made.
    ///
    /// ponytail: all are encoded before the first upload, so they are on disk together; the
    /// window uploads each as soon as it is ready. Stream them if a server runs out of space.
    async fn encode(
        &self,
        id: u64,
        options: &Options,
        tracks: &[Track],
        scratch: Option<&Path>,
        host: Arc<dyn Host>,
    ) -> Result<Vec<Option<PathBuf>>, String> {
        self.with(id, |batch| {
            batch.phase = Some("Creating videos");
            Ok(())
        })?;
        let output = match (&options.save_videos_to, scratch) {
            (Some(folder), _) => folder.clone(),
            (None, Some(dir)) => {
                std::fs::create_dir_all(dir).map_err(|e| format!("Failed to create temp directory: {e}"))?;
                dir.to_string_lossy().into_owned()
            }
            (None, None) => return Err("No folder for the videos".to_string()),
        };
        let request = BulkVideoRequest {
            image_inputs: tracks.iter().map(Track::image_input).collect(),
            audio_paths: tracks.iter().map(|t| t.path.clone()).collect(),
            output_path: output,
            config: VideoConfig { width: 1920, height: 1080 },
            normalize_audio: Some(options.normalize_audio),
            high_pass_filter: options.normalize_audio.then_some(options.high_pass_filter),
            export_normalized_audio: None,
            audio_export_path: None,
        };
        let result = jobs::create_videos(request, host, &self.0.cancellations).await?;
        let mut videos = vec![None; tracks.len()];
        for (position, video) in result.created {
            if let Some(slot) = videos.get_mut(position) {
                *slot = Some(PathBuf::from(video));
            }
        }
        Ok(videos)
    }

    async fn upload(&self, id: u64, tracks: &[Track], videos: &[Option<PathBuf>], host: &dyn Host) -> Result<(), String> {
        let requests = self.with(id, |batch| {
            if batch.cancelled {
                return Err("Cancelled".to_string());
            }
            batch.phase = Some("Uploading");
            let mut requests = Vec::new();
            let mut run = Vec::new();
            for ((track, video), &position) in tracks.iter().zip(videos).zip(&batch.run) {
                let Some(video) = video.as_ref().filter(|_| !batch.tracks[position].cancelled) else { continue };
                requests.push(track.upload_request(&video.to_string_lossy()));
                run.push(position);
            }
            batch.run = run;
            Ok(requests)
        })?;
        if requests.is_empty() {
            return Ok(());
        }
        upload_videos(BulkVideoUploadRequest { videos: requests }, host, &self.0.youtube, &self.0.cancellations)
            .await
            .map(|_| ())
    }

    /// Says how the run went: the only place that does.
    fn end(&self, id: u64, error: Option<String>) {
        let _ = self.with(id, |batch| {
            // A track left on the way was cancelled, or never got its turn.
            for track in batch.tracks.iter_mut().filter(|t| t.video_id.is_none() && t.status != Some("failed")) {
                let why = if batch.cancelled || track.cancelled { "Cancelled" } else { "Not published" };
                (track.status, track.message) = (Some("failed"), why.to_string());
            }
            let uploaded = batch.tracks.iter().filter(|t| t.video_id.is_some()).count();
            let failed = batch.tracks.len() - uploaded;
            batch.state = State::Done;
            batch.phase = None;
            batch.run.clear();
            let mut problems: Vec<String> =
                if batch.cancelled { vec!["Cancelled".to_string()] } else { error.into_iter().collect() };
            problems.append(&mut batch.warnings);
            if problems.is_empty() && failed == 0 {
                batch.success = Some(format!("Successfully uploaded {uploaded} video(s)!"));
            } else {
                let mut said = vec![format!("Uploaded {uploaded} video(s)")];
                if failed > 0 {
                    said.push(format!("{failed} not published"));
                }
                said.extend(problems);
                batch.error = Some(said.join(", "));
            }
            Ok(())
        });
    }

    async fn cancel_operation(&self, track: Option<usize>) {
        let cancellations = self.0.cancellations.lock().await;
        for operation in [OP_TYPE_BULK_VIDEO_CREATION, OP_TYPE_YOUTUBE_UPLOAD] {
            match track {
                Some(position) => cancellations.cancel_item(operation, &position.to_string()),
                None => cancellations.cancel(operation),
            };
        }
    }

    async fn cancel(&self, id: u64, track: Option<String>) -> Result<Value, String> {
        enum Then {
            Stop(Option<usize>),
            Answer(Value),
        }
        let then = {
            let mut shelf = self.shelf();
            let position = shelf.batches.iter().position(|b| b.id == id).ok_or("No such batch")?;
            let batch = &mut shelf.batches[position];
            match (batch.state, &track) {
                (State::Running, None) => {
                    batch.cancelled = true;
                    Then::Stop(None)
                }
                (State::Running, Some(path)) => {
                    let index = batch.tracks.iter().position(|t| &t.path == path);
                    let index = index.ok_or_else(|| format!("Not in this batch: {path}"))?;
                    batch.tracks[index].cancelled = true;
                    Then::Stop(batch.run.iter().position(|&i| i == index))
                }
                (_, Some(_)) => return Err("Only a running batch has tracks to cancel".to_string()),
                (State::Queued, None) => {
                    batch.state = State::Draft;
                    let read = batch.read();
                    shelf.queue.retain(|&queued| queued != id);
                    Then::Answer(read)
                }
                (State::Draft, None) => {
                    shelf.batches.remove(position);
                    Then::Answer(json!({ "batch_id": id, "discarded": true }))
                }
                (State::Done, None) => return Err("This batch is over".to_string()),
            }
        };
        match then {
            Then::Answer(value) => Ok(value),
            Then::Stop(item) => {
                // A track that is not in the request in progress only needs its flag.
                if item.is_some() || track.is_none() {
                    self.cancel_operation(item).await;
                }
                self.with(id, |batch| Ok(batch.read()))
            }
        }
    }

    /// Adds an upload to the history, at once: a crash must not lose what was published.
    fn record(&self, entry: Value) -> Result<(), String> {
        let host = self.0.host.as_ref();
        let _shelf = self.shelf();
        let mut history = preferences::history(host)?;
        if history.iter().all(|old| old["youtubeVideoId"] != entry["youtubeVideoId"]) {
            history.push(entry);
            preferences::save_history(host, history)?;
        }
        Ok(())
    }

    async fn sync_history(&self) -> Result<Value, String> {
        let host = self.0.host.as_ref();
        let ids: Vec<String> = preferences::history(host)?
            .iter()
            .filter(|u| u["processingStatus"] != "deleted")
            .filter_map(|u| u["youtubeVideoId"].as_str().map(String::from))
            .collect();
        if ids.is_empty() {
            return Ok(Value::Array(preferences::history(host)?));
        }
        let client = youtube_client(&self.0.youtube).await?;
        let statuses = client.check_video_processing_statuses(&ids, host).await;
        let statuses = statuses.map_err(|e| format!("Failed to check video processing status: {e}"))?;
        // Read again: a run may have added to it meanwhile.
        let _shelf = self.shelf();
        let mut history = preferences::history(host)?;
        for status in statuses {
            let status = serde_json::to_value(status).map_err(|e| e.to_string())?;
            if let Some(upload) = history.iter_mut().find(|u| u["youtubeVideoId"] == status["video_id"]) {
                upload["processingStatus"] = status["status"].clone();
                upload["processingStatusCheckedAt"] = status["checked_at"].clone();
                upload["processingFailureReason"] = status["failure_reason"].clone();
            }
        }
        preferences::save_history(host, history.clone())?;
        Ok(Value::Array(history))
    }

    fn update_preferences(&self, changes: Value) -> Result<Value, String> {
        // Held from read to write: two changes at once must both stay.
        let _shelf = self.shelf();
        let changes = changes.as_object().ok_or("changes must be an object")?;
        let prefs = merged_preferences(&self.preferences()?, changes)?;
        preferences::save(self.0.host.as_ref(), &prefs)?;
        serde_json::to_value(prefs).map_err(|e| e.to_string())
    }

    async fn answer(&self, method: &str, mut params: Value) -> Result<Value, String> {
        let id = params["batch_id"].as_u64();
        let id = || id.ok_or_else(|| "batch_id is missing".to_string());
        match method {
            "list_batches" => Ok(self
                .shelf()
                .batches
                .iter()
                .map(|b| {
                    let kind = if b.kind == Kind::Audio { "audio" } else { "video" };
                    json!({ "batch_id": b.id, "kind": kind, "state": b.state.name(), "agent": true })
                })
                .collect()),
            "create_batch" => {
                let files = serde_json::from_value(params["files"].take()).map_err(|e| e.to_string())?;
                self.create(files).await
            }
            "update_batch" => {
                let id = id()?;
                let update = serde_json::from_value(params).map_err(|e| e.to_string())?;
                self.update(id, update).await
            }
            "get_batch" => self.with(id()?, |batch| Ok(batch.read())),
            "start_batch" => self.start(id()?),
            "cancel_batch" => self.cancel(id()?, params["track"].as_str().map(String::from)).await,
            "update_preferences" => self.update_preferences(params),
            "sync_history" => self.sync_history().await,
            _ => Err(format!("Unknown request: {method}")),
        }
    }
}

impl Batches for Engine {
    fn ask<'a>(&'a self, method: &'a str, params: Value) -> Reply<'a> {
        Box::pin(self.answer(method, params))
    }
}

/// The host of one run: what video creation and upload report goes to the batch.
struct RunHost {
    engine: Engine,
    id: u64,
}

impl RunHost {
    fn progress(&self, event: &str, payload: &Value) {
        let engine = &self.engine;
        let mut entry = None;
        let mut warning = None;
        // A cancel that arrived before the operation had registered is sent again.
        let mut again: Option<Option<usize>> = None;
        let found = engine.with(self.id, |batch| {
            let position = payload["index"].as_u64();
            let index = match (event, position) {
                // Sent without its position in the request: the track being uploaded.
                ("youtube-upload-progress", _) => batch
                    .run
                    .iter()
                    .copied()
                    .find(|&i| batch.tracks[i].status == Some("uploading")),
                (_, Some(position)) => batch.run.get(position as usize).copied(),
                _ => None,
            };
            let Some(track) = index.map(|i| &mut batch.tracks[i]) else { return Ok(()) };
            if event.ends_with("-start") {
                again = match (batch.cancelled, track.cancelled) {
                    (true, _) => Some(None),
                    (false, true) => Some(position.map(|p| p as usize)),
                    _ => None,
                };
            }
            let text = |key: &str| payload[key].as_str().map(String::from);
            match event {
                "video-progress-start" => (track.status, track.message) = (Some("processing"), "Starting...".into()),
                "video-progress-update" => track.message = text("message").unwrap_or_default(),
                "video-progress-complete" if payload["success"] == json!(true) => {
                    (track.status, track.message) = (Some("pending"), "Video created".into())
                }
                "youtube-upload-start" => (track.status, track.message) = (Some("uploading"), "Uploading…".into()),
                "youtube-upload-progress" => track.message = text("message").unwrap_or_default(),
                "youtube-upload-complete" if payload["success"] == json!(true) => {
                    let video_id = text("video_id").unwrap_or_default();
                    warning = text("warning").map(|warning| format!("{}: {warning}", track.title));
                    (track.status, track.message) =
                        (Some("completed"), text("warning").unwrap_or_else(|| "Published".into()));
                    track.url = Some(format!("https://www.youtube.com/watch?v={video_id}"));
                    entry = Some(track.history_entry(&video_id));
                    track.video_id = Some(video_id);
                }
                "video-progress-complete" | "youtube-upload-complete" => {
                    (track.status, track.message) = (Some("failed"), text("error").unwrap_or_else(|| "Failed".into()))
                }
                _ => {}
            }
            Ok(())
        });
        if found.is_err() {
            return;
        }
        if let Some(Err(e)) = entry.map(|entry| engine.record(entry)) {
            tracing::error!("Published, but not written to the history: {e}");
            warning = Some(format!("Published, but not written to the history: {e}"));
        }
        if let Some(warning) = warning {
            let _ = engine.with(self.id, |batch| {
                batch.warnings.push(warning);
                Ok(())
            });
        }
        if let (Some(item), Ok(cancellations)) = (again, engine.0.cancellations.try_lock()) {
            for operation in [OP_TYPE_BULK_VIDEO_CREATION, OP_TYPE_YOUTUBE_UPLOAD] {
                match item {
                    Some(item) => cancellations.cancel_item(operation, &item.to_string()),
                    None => cancellations.cancel(operation),
                };
            }
        }
    }
}

impl Host for RunHost {
    fn resource_dir(&self) -> Option<PathBuf> {
        self.engine.0.host.resource_dir()
    }
    fn data_dir(&self) -> anyhow::Result<PathBuf> {
        self.engine.0.host.data_dir()
    }
    fn get(&self, key: &str) -> anyhow::Result<Option<Value>> {
        self.engine.0.host.get(key)
    }
    fn set(&self, key: &str, value: Value) -> anyhow::Result<()> {
        self.engine.0.host.set(key, value)
    }
    fn delete(&self, key: &str) -> anyhow::Result<()> {
        self.engine.0.host.delete(key)
    }
    fn emit(&self, event: &str, payload: Value) {
        self.progress(event, &payload);
    }
    fn open_url(&self, url: &str) -> anyhow::Result<()> {
        self.engine.0.host.open_url(url)
    }
}

#[cfg(test)]
mod tests;
