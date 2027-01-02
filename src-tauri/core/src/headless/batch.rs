//! A batch of the headless server: what it holds, what an agent may change, and the requests it
//! gives. The same rules as the upload screens (`src/composables`, `src/lib/mcp`).

use crate::domain::discogs_models::DiscogsRelease;
use crate::domain::youtube_models::VideoUploadRequest;
use crate::domain::{FitMode, ImageInput, ImageStyle};
use crate::infrastructure::audio_metadata::AudioMetadata;
use crate::preferences::{AppPreferences, DescriptionTemplateBlock};
use crate::utils::{validate_youtube_description, validate_youtube_tags, validate_youtube_title};
use chrono::{DateTime, Local, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

const AUDIO_EXTENSIONS: [&str; 8] = ["mp3", "wav", "flac", "aac", "m4a", "ogg", "aif", "aiff"];
const VIDEO_EXTENSIONS: [&str; 5] = ["mp4", "mov", "avi", "mkv", "webm"];
const PRIVACY: [&str; 4] = ["public", "unlisted", "private", "draft"];
const CATEGORIES: [(&str, &str); 15] = [
    ("1", "Film & Animation"),
    ("2", "Autos & Vehicles"),
    ("10", "Music"),
    ("15", "Pets & Animals"),
    ("17", "Sports"),
    ("19", "Travel & Events"),
    ("20", "Gaming"),
    ("22", "People & Blogs"),
    ("23", "Comedy"),
    ("24", "Entertainment"),
    ("25", "News & Politics"),
    ("26", "Howto & Style"),
    ("27", "Education"),
    ("28", "Science & Technology"),
    ("29", "Nonprofits & Activism"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Audio files: a video is made for each, then uploaded.
    Audio,
    /// Videos, uploaded as they are.
    Video,
}

/// The kind of batch these files make. Both kinds, or anything else, is refused.
pub fn kind_of(files: &[String]) -> Result<Kind, String> {
    let all = |extensions: &[&str]| {
        files.iter().all(|file| {
            let extension = Path::new(file).extension().and_then(|e| e.to_str()).unwrap_or_default();
            extensions.contains(&extension.to_lowercase().as_str())
        })
    };
    match () {
        _ if files.is_empty() => {}
        _ if all(&AUDIO_EXTENSIONS) => return Ok(Kind::Audio),
        _ if all(&VIDEO_EXTENSIONS) => return Ok(Kind::Video),
        _ => {}
    }
    Err("Give audio files or video files, not both and not anything else".to_string())
}

#[derive(Debug, Clone)]
pub struct Track {
    pub path: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub category_id: String,
    pub privacy: String,
    /// Local time to the minute, as the app's date field holds it.
    pub publish_at: Option<String>,
    pub playlist_id: Option<String>,
    pub made_for_kids: bool,
    pub release: Option<DiscogsRelease>,
    /// For audio files.
    pub image: ImageInput,
    pub status: Option<&'static str>,
    pub message: String,
    pub url: Option<String>,
    pub video_id: Option<String>,
    pub cancelled: bool,
}

impl Track {
    /// A track as it is added, with the user's defaults. `tags` are those of an audio file.
    pub fn new(path: &str, tags: Option<&AudioMetadata>, prefs: &AppPreferences) -> Self {
        let named = tags.map(|t| {
            let parts = [&t.artist, &t.title];
            parts.into_iter().flatten().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(" - ")
        });
        let stem = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let title = named.filter(|n| !n.is_empty()).unwrap_or_else(|| stem.to_string());
        Self {
            path: path.to_string(),
            title: if title.is_empty() { "Untitled".to_string() } else { title },
            description: String::new(),
            tags: Vec::new(),
            category_id: prefs.default_category_id.clone().unwrap_or_else(|| "10".to_string()),
            privacy: prefs
                .default_privacy_status
                .clone()
                .filter(|p| PRIVACY.contains(&p.as_str()))
                .unwrap_or_else(|| "private".to_string()),
            publish_at: None,
            playlist_id: prefs.default_playlist_id.clone(),
            made_for_kids: false,
            release: None,
            image: ImageInput {
                // The cover of the file, which the tag reader leaves out for a file that says
                // nothing else about itself.
                image_url: tags.and_then(|t| t.image_data_url.clone()),
                image_style: Some(
                    prefs.default_image_style.as_deref().and_then(parse_style).unwrap_or_default(),
                ),
                fit_mode: Some(prefs.default_fit_mode.as_deref().and_then(parse_fit).unwrap_or_default()),
                background_predefined_id: prefs.default_background_predefined_id.clone(),
                ..ImageInput::default()
            },
            status: None,
            message: String::new(),
            url: None,
            video_id: None,
            cancelled: false,
        }
    }

    fn has_background(&self) -> bool {
        let image = &self.image;
        [&image.background_path, &image.background_url, &image.background_predefined_id]
            .into_iter()
            .any(|b| b.as_deref().is_some_and(|b| !b.is_empty()))
    }

    fn has_main_image(&self) -> bool {
        [&self.image.image_path, &self.image.image_url].into_iter().any(|i| i.as_deref().is_some_and(|i| !i.is_empty()))
    }

    pub fn has_image(&self) -> bool {
        match self.image.image_style {
            Some(ImageStyle::BackgroundOnly) => self.has_background(),
            _ => self.has_main_image(),
        }
    }

    /// The image as video creation takes it.
    pub fn image_input(&self) -> ImageInput {
        let mut image = self.image.clone();
        match image.image_style {
            Some(ImageStyle::BackgroundOnly) => {
                (image.image_path, image.image_url, image.fit_mode) = (None, None, None);
            }
            Some(ImageStyle::CustomBackground) if !self.has_background() => {
                image.image_style = Some(ImageStyle::Automatic);
            }
            _ => {}
        }
        image
    }

    /// Why this track cannot be published, checked before anything is encoded.
    pub fn problem(&self) -> Option<String> {
        let found = validate_youtube_title(&self.title)
            .and_then(|()| validate_youtube_description(&self.description))
            .and_then(|()| validate_youtube_tags(&self.tags));
        if let Err(problem) = found {
            return Some(problem);
        }
        let past = self.privacy == "private"
            && self.publish_at.as_deref().and_then(parse_date).is_some_and(|date| date <= Utc::now());
        past.then(|| "Scheduled for a date in the past".to_string())
    }

    /// The upload of this track, from the video at `video_path`.
    pub fn upload_request(&self, video_path: &str) -> VideoUploadRequest {
        let publish_at = self
            .publish_at
            .as_deref()
            .filter(|_| self.privacy == "private")
            .and_then(parse_date)
            .map(|date| date.to_rfc3339_opts(SecondsFormat::Millis, true));
        VideoUploadRequest {
            video_path: video_path.to_string(),
            title: self.title.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            category_id: self.category_id.clone(),
            privacy_status: if self.privacy == "draft" { "private".to_string() } else { self.privacy.clone() },
            self_declared_made_for_kids: self.made_for_kids,
            publish_at,
            playlist_id: self.playlist_id.clone().filter(|id| !id.is_empty()),
        }
    }

    /// The line this upload adds to the history.
    pub fn history_entry(&self, video_id: &str) -> Value {
        let release = self.release.as_ref();
        json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "title": if self.title.is_empty() { video_id } else { &self.title },
            "youtubeVideoId": video_id,
            "youtubeUrl": format!("https://www.youtube.com/watch?v={video_id}"),
            "discogsReleaseId": release.map(|r| r.id),
            "discogsReleaseUrl": release.map(release_url),
            "discogsReleaseTitle": release.map(|r| r.title.clone()),
            "uploadedAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            "processingStatus": "uploaded",
        })
    }

    /// The track as an agent reads it.
    pub fn state(&self, kind: Kind) -> Value {
        let mut state = json!({
            "path": self.path,
            "title": self.title,
            "description": self.description,
            "tags": self.tags,
            "category_id": self.category_id,
            "privacy": self.privacy,
            "publish_at": self.publish_at,
            "playlist_id": self.playlist_id,
            "made_for_kids": self.made_for_kids,
            "discogs_release_id": self.release.as_ref().map(|r| r.id),
            "errors": if kind == Kind::Audio && !self.has_image() { vec!["No image"] } else { vec![] },
            "status": self.status,
            "message": self.message,
            "url": self.url,
        });
        if kind == Kind::Audio {
            let image = &self.image;
            let source = image.image_path.clone().or_else(|| {
                let url = image.image_url.clone()?;
                // Cover art is a data URL: too long to be of use.
                Some(if url.starts_with("data:") { "cover art of the file".to_string() } else { url })
            });
            state["image"] = json!({ "source": source, "style": image.image_style, "fit_mode": image.fit_mode });
        }
        state
    }
}

/// Tracks of one album share their image: those without one take the first there is.
pub fn share_album_images(tracks: &mut [Track], albums: &[Option<String>]) {
    let album = |index: usize| albums.get(index).and_then(Option::as_deref).map(str::trim).filter(|a| !a.is_empty());
    for index in 0..tracks.len() {
        let Some(name) = album(index) else { continue };
        if tracks[index].has_image() {
            continue;
        }
        let found = (0..tracks.len()).find(|&other| album(other) == Some(name) && tracks[other].has_image());
        if let Some(other) = found {
            tracks[index].image = tracks[other].image.clone();
        }
    }
}

fn parse_style(style: &str) -> Option<ImageStyle> {
    serde_json::from_value(json!(style)).ok()
}

fn parse_fit(fit: &str) -> Option<FitMode> {
    serde_json::from_value(json!(fit)).ok()
}

/// ISO 8601, or a local date and time without a time zone.
fn parse_date(text: &str) -> Option<DateTime<Utc>> {
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Some(date.with_timezone(&Utc));
    }
    let naive = ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"]
        .into_iter()
        .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())?;
    Local.from_local_datetime(&naive).earliest().map(|date| date.with_timezone(&Utc))
}

// Description and tags from a Discogs release

/// `Name (2)` is how Discogs tells namesakes apart.
fn discogs_name(name: &str) -> String {
    let name = name.trim_end();
    let numbered = name.strip_suffix(')').and_then(|n| n.rsplit_once('('));
    match numbered {
        Some((rest, number)) if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) => {
            rest.trim_end().to_string()
        }
        _ => name.to_string(),
    }
}

fn unique(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = Vec::new();
    for value in values {
        if !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen
}

fn release_url(release: &DiscogsRelease) -> String {
    let uri = release.uri.clone().filter(|uri| !uri.is_empty());
    uri.unwrap_or_else(|| format!("https://www.discogs.com/release/{}", release.id))
}

fn template_line(tag: &str, release: Option<&DiscogsRelease>, title: &str) -> Option<String> {
    let Some(release) = release else {
        return (tag == "release" && !title.is_empty()).then(|| title.to_string());
    };
    let list = |label: &str, values: Vec<String>| (!values.is_empty()).then(|| format!("{label}: {}", values.join(", ")));
    match tag {
        "artist" => list("Artists", release.artists.iter().map(|a| discogs_name(&a.name)).collect()),
        "release" => Some(format!("Release: {}", release.title)),
        "year" => release.year.filter(|&year| year != 0).map(|year| format!("Year: {year}")),
        "label" => list("Label", unique(release.labels.iter().map(|l| discogs_name(&l.name)))),
        "catalogNumber" => list("Catalogue Number", unique(release.labels.iter().filter_map(|l| l.catno.clone()))),
        "genres" => list("Genres", release.genres.clone()),
        "styles" => list("Styles", release.styles.clone()),
        "discogsUrl" => Some(format!("Discogs: {}", release_url(release))),
        _ => None,
    }
}

/// What the user's template says about a track, or `None` when it says nothing.
pub fn describe(
    template: Option<&[DescriptionTemplateBlock]>,
    release: Option<&DiscogsRelease>,
    title: &str,
) -> Option<String> {
    let lines: Vec<String> = template?
        .iter()
        .filter(|block| block.enabled)
        .filter_map(|block| match block.kind.as_str() {
            "tag" => template_line(block.tag_key.as_deref()?, release, title),
            "text" => block.content.clone().filter(|content| !content.is_empty()),
            _ => None,
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Links a release and fills what the app fills from it.
fn link_release(track: &mut Track, release: &DiscogsRelease, template: Option<&[DescriptionTemplateBlock]>) {
    let basic: Vec<DescriptionTemplateBlock> = ["artist", "release", "year", "label", "genres", "styles", "discogsUrl"]
        .into_iter()
        .map(|tag| DescriptionTemplateBlock {
            id: tag.to_string(),
            kind: "tag".to_string(),
            enabled: true,
            tag_key: Some(tag.to_string()),
            content: None,
        })
        .collect();
    let title = track.title.clone();
    track.description = describe(template, Some(release), &title)
        .or_else(|| describe(Some(&basic), Some(release), &title))
        .unwrap_or_default();
    let tags = unique(
        release
            .genres
            .iter()
            .chain(&release.styles)
            .cloned()
            .chain(release.artists.iter().map(|a| discogs_name(&a.name)))
            .chain(release.labels.iter().map(|l| discogs_name(&l.name))),
    );
    // A release without genres, artists or labels leaves the tags alone.
    if !tags.is_empty() {
        track.tags = tags;
    }
    track.release = Some(release.clone());
}

// Changes asked by an agent

#[derive(Debug, Default, Deserialize)]
pub struct Image {
    pub image_path: Option<String>,
    pub image_url: Option<String>,
    pub style: Option<String>,
    pub fit_mode: Option<String>,
    pub background_path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Update {
    pub tracks: Option<Vec<String>>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    pub category_id: Option<String>,
    pub privacy: Option<String>,
    pub publish_at: Option<String>,
    pub playlist_id: Option<String>,
    pub made_for_kids: Option<bool>,
    pub discogs_release_id: Option<u64>,
    pub apply_template: Option<bool>,
    pub image: Option<Image>,
    pub normalize_audio: Option<bool>,
    pub high_pass_filter: Option<bool>,
    pub save_videos_to: Option<String>,
}

impl Update {
    fn changes_audio_only(&self) -> bool {
        self.image.is_some()
            || self.normalize_audio.is_some()
            || self.high_pass_filter.is_some()
            || self.save_videos_to.is_some()
    }

    /// Everything that can be refused is checked before anything changes. Returns the positions
    /// of the tracks to change.
    fn check(&self, tracks: &[Track], kind: Kind) -> Result<Vec<usize>, String> {
        if kind == Kind::Video && self.changes_audio_only() {
            return Err("Images and audio options are for audio files: these videos are uploaded as they are".into());
        }
        let chosen: Vec<usize> = match self.tracks.as_deref().filter(|t| !t.is_empty()) {
            None => (0..tracks.len()).collect(),
            Some(paths) => {
                let position = |path: &String| tracks.iter().position(|t| &t.path == path);
                let unknown: Vec<&str> =
                    paths.iter().filter(|p| position(p).is_none()).map(String::as_str).collect();
                if !unknown.is_empty() {
                    return Err(format!("Not in this batch: {}", unknown.join(", ")));
                }
                paths.iter().filter_map(position).collect()
            }
        };
        if self.title.is_some() && chosen.len() != 1 {
            return Err("A title needs exactly one track".into());
        }
        if let Some(category) = &self.category_id {
            if !CATEGORIES.iter().any(|(id, _)| id == category) {
                let known: Vec<String> = CATEGORIES.iter().map(|(id, name)| format!("{id} {name}")).collect();
                return Err(format!("Unknown category. Use one of: {}", known.join(", ")));
            }
        }
        if self.privacy.as_deref().is_some_and(|p| !PRIVACY.contains(&p)) {
            return Err("Privacy is public, unlisted, private or draft".into());
        }
        if let Some(date) = self.publish_at.as_deref().filter(|d| !d.is_empty()) {
            if parse_date(date).is_none_or(|date| date <= Utc::now()) {
                return Err("publish_at must be a date in the future, in ISO 8601".into());
            }
            if self.privacy.as_deref().is_some_and(|p| p != "private") {
                return Err("Only a private video can be scheduled".into());
            }
        }
        if let Some(image) = &self.image {
            if image.style.as_deref().is_some_and(|s| parse_style(s).is_none()) {
                return Err("Style is one of automatic, fit16x9, custom-background, background-only".into());
            }
            if image.fit_mode.as_deref().is_some_and(|f| parse_fit(f).is_none()) {
                return Err("Fit mode is contain or cover".into());
            }
            let given = |v: &Option<String>| v.as_deref().is_some_and(|v| !v.is_empty());
            if given(&image.image_path) && given(&image.image_url) {
                return Err("Give image_path or image_url, not both".into());
            }
        }
        Ok(chosen)
    }

    /// Changes the tracks. `release` is the one of `discogs_release_id`. The batch's options are
    /// the caller's.
    pub fn apply(
        &self,
        tracks: &mut [Track],
        kind: Kind,
        release: Option<&DiscogsRelease>,
        prefs: &AppPreferences,
    ) -> Result<(), String> {
        let chosen = self.check(tracks, kind)?;
        let template = prefs.description_template_blocks.as_deref();
        for index in chosen {
            let track = &mut tracks[index];
            if let Some(release) = release {
                link_release(track, release, template);
            }
            if self.apply_template == Some(true) {
                if let Some(description) = describe(template, track.release.as_ref(), &track.title) {
                    track.description = description;
                }
            }
            if let Some(title) = &self.title {
                track.title.clone_from(title);
            }
            if let Some(description) = &self.description {
                track.description.clone_from(description);
            }
            if let Some(tags) = &self.tags {
                track.tags.clone_from(tags);
            }
            if let Some(category) = &self.category_id {
                track.category_id.clone_from(category);
            }
            if let Some(playlist) = &self.playlist_id {
                track.playlist_id = Some(playlist.clone()).filter(|p| !p.is_empty());
            }
            if let Some(kids) = self.made_for_kids {
                track.made_for_kids = kids;
            }
            if let Some(privacy) = &self.privacy {
                track.privacy.clone_from(privacy);
                if privacy != "private" {
                    track.publish_at = None;
                }
            }
            match self.publish_at.as_deref() {
                Some("") => track.publish_at = None,
                Some(date) => {
                    track.privacy = "private".to_string();
                    track.publish_at = parse_date(date)
                        .map(|date| date.with_timezone(&Local).format("%Y-%m-%dT%H:%M").to_string());
                }
                None => {}
            }
            if let Some(image) = &self.image {
                apply_image(&mut track.image, image);
            }
        }
        Ok(())
    }
}

fn apply_image(target: &mut ImageInput, image: &Image) {
    let given = |v: &Option<String>| v.clone().filter(|v| !v.is_empty());
    if let Some(path) = given(&image.image_path) {
        (target.image_path, target.image_url) = (Some(path), None);
    }
    if let Some(url) = given(&image.image_url) {
        (target.image_path, target.image_url) = (None, Some(url));
    }
    if let Some(style) = image.style.as_deref().and_then(parse_style) {
        target.image_style = Some(style);
    }
    if let Some(fit) = image.fit_mode.as_deref().and_then(parse_fit) {
        target.fit_mode = Some(fit);
    }
    if let Some(background) = given(&image.background_path) {
        target.background_path = Some(background);
        (target.background_url, target.background_predefined_id) = (None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(artist: &str, title: &str, cover: Option<&str>) -> AudioMetadata {
        AudioMetadata {
            artist: Some(artist.into()),
            title: Some(title.into()),
            album: Some("Night Drive".into()),
            image_data_url: cover.map(Into::into),
        }
    }

    fn release() -> DiscogsRelease {
        serde_json::from_value(json!({
            "id": 7, "title": "Night Drive", "year": 1998, "uri": "",
            "artists": [{ "name": "Ada (2)", "id": 1 }],
            "labels": [{ "name": "Wax", "catno": "W1", "id": 2 }, { "name": "Wax", "catno": "W1", "id": 2 }],
            "genres": ["Electronic"], "styles": ["House"], "tracklist": [], "images": [],
        }))
        .expect("a release")
    }

    fn track(prefs: &AppPreferences) -> Track {
        Track::new("/rips/a.wav", Some(&tags("Ada", "One", Some("data:image/png;base64,AA"))), prefs)
    }

    fn apply(track: &mut Track, update: Value, release: Option<&DiscogsRelease>) -> Result<(), String> {
        let update: Update = serde_json::from_value(update).expect("an update");
        update.apply(std::slice::from_mut(track), Kind::Audio, release, &AppPreferences::default())
    }

    #[test]
    fn a_new_track_takes_the_tags_and_the_defaults() {
        let prefs = AppPreferences { default_playlist_id: Some("PL".into()), ..Default::default() };
        let track = track(&prefs);
        assert_eq!(track.title, "Ada - One");
        assert_eq!((track.privacy.as_str(), track.category_id.as_str()), ("private", "10"));
        assert!(track.has_image());

        let bare = Track::new("/rips/B side.flac", None, &prefs);
        assert_eq!(bare.title, "B side");
        assert_eq!(bare.state(Kind::Audio)["errors"], json!(["No image"]));
    }

    #[test]
    fn the_request_is_the_one_the_app_sends() {
        let mut track = track(&AppPreferences::default());
        track.privacy = "draft".into();
        track.playlist_id = Some(String::new());
        let request = serde_json::to_value(track.upload_request("/tmp/a.mp4")).unwrap();
        assert_eq!(request["privacy_status"], "private");
        assert_eq!(request["publish_at"], Value::Null);
        assert_eq!(request["playlist_id"], Value::Null);

        apply(&mut track, json!({ "publish_at": "2099-03-05T18:00:00Z" }), None).unwrap();
        assert_eq!(track.privacy, "private");
        assert_eq!(track.upload_request("/tmp/a.mp4").publish_at.as_deref(), Some("2099-03-05T18:00:00.000Z"));
    }

    #[test]
    fn a_release_fills_the_description_and_tags() {
        let mut track = track(&AppPreferences::default());
        apply(&mut track, json!({ "discogs_release_id": 7 }), Some(&release())).unwrap();
        assert_eq!(
            track.description,
            "Artists: Ada\nRelease: Night Drive\nYear: 1998\nLabel: Wax\nGenres: Electronic\nStyles: House\n\
             Discogs: https://www.discogs.com/release/7"
        );
        assert_eq!(track.tags, ["Electronic", "House", "Ada", "Wax"]);
        assert_eq!(track.history_entry("v1")["discogsReleaseId"], 7);
    }

    #[test]
    fn nothing_changes_when_something_is_refused() {
        let mut track = track(&AppPreferences::default());
        for refused in [
            json!({ "title": "x", "privacy": "friends" }),
            json!({ "title": "x", "publish_at": "2001-01-01T00:00:00Z" }),
            json!({ "title": "x", "tracks": ["/rips/other.wav"] }),
            json!({ "title": "x", "category_id": "3" }),
            json!({ "title": "x", "image": { "image_path": "/a.png", "image_url": "https://x" } }),
        ] {
            assert!(apply(&mut track, refused.clone(), None).is_err(), "{refused}");
        }
        assert_eq!(track.title, "Ada - One");
    }

    #[test]
    fn an_album_shares_its_cover_and_kinds_are_not_mixed() {
        let prefs = AppPreferences::default();
        let mut tracks = vec![track(&prefs), Track::new("/rips/b.wav", Some(&tags("Ada", "Two", None)), &prefs)];
        share_album_images(&mut tracks, &[Some("Night Drive".into()), Some("Night Drive ".into())]);
        assert!(tracks[1].has_image());

        let files = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(kind_of(&files(&["/a.WAV", "/b.mp3"])), Ok(Kind::Audio));
        assert_eq!(kind_of(&files(&["/a.mp4"])), Ok(Kind::Video));
        assert!(kind_of(&files(&["/a.mp4", "/a.wav"])).is_err());
        assert!(kind_of(&[]).is_err());
    }
}
