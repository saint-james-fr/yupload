//! Runs real FFmpeg through the normalization and video creation code paths.
//! Uses `ffmpeg` from PATH: CI puts the bundled binary of each platform there.

#![allow(clippy::disallowed_methods)] // test process, no window to hide

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use yupload_lib::domain::models::VideoConfig;
use yupload_lib::infrastructure::audio_normalizer::{
    normalize_audio_file, normalize_audio_files_to_directory, normalize_audio_files_with_export,
};
use yupload_lib::infrastructure::audio_metadata::AudioMetadata;
use yupload_lib::infrastructure::video_creator::{create_video, EncodeControl, VideoRequest};

fn work_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yupload-smoke-{}-{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg(args: &[&str], output: &Path) {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(output)
        .status()
        .expect("ffmpeg must be on PATH");
    assert!(status.success(), "ffmpeg failed to generate {output:?}");
}

/// Returns the stream description FFmpeg prints for a file.
fn probe(path: &Path) -> String {
    let out = Command::new("ffmpeg").arg("-i").arg(path).output().unwrap();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn tone(dir: &Path) -> PathBuf {
    tone_of(dir, 3)
}

fn tone_of(dir: &Path, seconds: u32) -> PathBuf {
    let path = dir.join("tone.wav");
    let source = format!("sine=frequency=440:duration={seconds}");
    ffmpeg(&["-f", "lavfi", "-i", &source], &path);
    path
}

fn video_request(dir: &Path, audio: &Path) -> VideoRequest {
    let image = dir.join("cover.jpg");
    ffmpeg(&["-f", "lavfi", "-i", "color=c=red:s=1920x1080", "-frames:v", "1"], &image);
    VideoRequest {
        image_path: image.to_string_lossy().into_owned(),
        audio_path: audio.to_string_lossy().into_owned(),
        output_path: dir.to_string_lossy().into_owned(),
        config: VideoConfig { width: 1920, height: 1080 },
        title: "Smoke test".into(),
    }
}

/// Encodes a track far too long to finish, stops it through `control`, and expects no file left.
fn assert_stops(name: &str, timeout: Duration, cancel_on_progress: bool, expected: &str) {
    let dir = work_dir(name);
    let request = video_request(&dir, &tone_of(&dir, 1200));
    let encoding = Cell::new(false);
    let started = Instant::now();

    let error = create_video(
            &request,
            None,
            None,
            EncodeControl {
                cancelled: &|| cancel_on_progress && encoding.get(),
                on_progress: &|_| encoding.set(true),
                timeout,
            },
        )
        .unwrap_err();

    assert!(error.to_string().contains(expected), "{error}");
    assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    assert!(!dir.join("Smoke test.mp4").exists(), "partial file left behind");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn cancelling_kills_ffmpeg_and_removes_the_partial_file() {
    assert_stops("cancel", Duration::from_secs(60), true, "Cancelled");
}

#[test]
fn a_timeout_kills_ffmpeg_and_removes_the_partial_file() {
    assert_stops("timeout", Duration::from_secs(2), false, "timed out");
}

#[test]
fn normalizes_a_track() {
    let dir = work_dir("normalize");
    let input = tone(&dir);
    for ext in ["wav", "mp3", "flac"] {
        let output = dir.join(format!("normalized.{ext}"));
        normalize_audio_file(input.to_str().unwrap(), output.to_str().unwrap(), true, None, None)
            .unwrap_or_else(|e| panic!("{ext}: {e:#}"));
        let info = probe(&output);
        // WAV has no channel layout: older FFmpeg prints "2 channels" instead of "stereo".
        assert!(info.contains("44100 Hz, stereo") || info.contains("44100 Hz, 2 channels"), "{ext}: {info}");
    }
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn creates_a_video_from_one_image_and_one_track() {
    let dir = work_dir("video");
    // Long enough for an end that overshoots the sound to show: 3 s always came out right.
    let audio = tone_of(&dir, 60);
    let request = video_request(&dir, &audio);
    let progress = RefCell::new(Vec::new());
    let video = create_video(
            &request,
            None,
            None,
            EncodeControl {
                cancelled: &|| false,
                on_progress: &|done| progress.borrow_mut().push(done),
                timeout: Duration::from_secs(60),
            },
        )
        .unwrap();

    let progress = progress.into_inner();
    assert!(progress.windows(2).all(|w| w[0] <= w[1]), "{progress:?}");
    assert!(progress.last().is_some_and(|done| *done > 0.9), "{progress:?}");

    let info = probe(Path::new(&video));
    assert!(info.contains("Video: h264"), "{info}");
    assert!(info.contains("1920x1080"), "{info}");
    assert!(info.contains("Audio: aac"), "{info}");
    // A still picture at 2 fps, and no longer than the 60 s of sound.
    assert!(info.contains(" 2 fps"), "{info}");
    assert!(info.contains("Duration: 00:01:00.0"), "{info}");
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn a_track_that_cannot_be_normalized_is_reported_and_the_others_are_exported() {
    let dir = work_dir("export");
    let good = tone(&dir).to_string_lossy().into_owned();
    let broken = dir.join("broken.wav");
    std::fs::write(&broken, "not audio").unwrap();
    let broken = broken.to_string_lossy().into_owned();
    let export = dir.join("export");

    let results = normalize_audio_files_with_export(
        vec![good.clone(), broken.clone()],
        2,
        false,
        Some(export.to_string_lossy().into_owned()),
        None,
        None,
    )
    .await
    .unwrap();

    assert_eq!(results.temp.len(), 1);
    assert_eq!(results.temp[0].0, good);
    assert_eq!(results.failed.len(), 1);
    assert_eq!(results.failed[0].0, broken);
    assert!(results.failed[0].1.contains("FFmpeg"), "{:?}", results.failed);
    assert_eq!(results.exported, vec![export.join("tone-normalized.wav").to_string_lossy().into_owned()]);
    assert!(probe(Path::new(&results.exported[0])).contains("44100 Hz"));
    assert!(results.failed_exports.is_empty());

    let temp = results.temp[0].1.path().to_path_buf();
    drop(results);
    assert!(!temp.exists(), "temporary file left behind");
    std::fs::remove_dir_all(dir).ok();
}

/// A cover picture inside the file is a video stream: it must not stop the encoders that refuse one.
#[test]
fn normalizes_a_track_that_holds_its_cover() {
    let dir = work_dir("cover");
    let (sound, cover) = (tone(&dir), dir.join("cover.jpg"));
    ffmpeg(&["-f", "lavfi", "-i", "color=c=red:s=300x300", "-frames:v", "1"], &cover);
    let input = dir.join("with-cover.mp3");
    let (sound, cover) = (sound.to_str().unwrap(), cover.to_str().unwrap());
    ffmpeg(
        &["-i", sound, "-i", cover, "-map", "0:a", "-map", "1:v", "-c:v", "copy", "-disposition:v", "attached_pic"],
        &input,
    );
    let encoders = Command::new("ffmpeg").args(["-hide_banner", "-encoders"]).output().unwrap().stdout;
    let has_vorbis = String::from_utf8_lossy(&encoders).contains("libvorbis");
    for ext in ["m4a", "ogg", "aac", "wav", "mp3", "flac", "aiff"] {
        // The bundled FFmpeg has it, a developer's own may not.
        if ext == "ogg" && !has_vorbis {
            continue;
        }
        let output = dir.join(format!("normalized.{ext}"));
        normalize_audio_file(input.to_str().unwrap(), output.to_str().unwrap(), false, None, None)
            .unwrap_or_else(|e| panic!("{ext}: {e:#}"));
    }
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn two_tracks_with_the_same_name_do_not_replace_each_other() {
    let dir = work_dir("same-name");
    let tracks: Vec<String> = ["a", "b"]
        .map(|folder| {
            let folder = dir.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            tone(&folder).to_string_lossy().into_owned()
        })
        .into();

    let (written, failed) =
        normalize_audio_files_to_directory(tracks, dir.to_str().unwrap(), 2, false, true, None, None)
            .await
            .unwrap();

    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(written.len(), 2);
    assert_ne!(written[0], written[1]);
    std::fs::remove_dir_all(dir).ok();
}

/// Mean or peak level in dB of a stretch of a file, as `volumedetect` reports it.
fn volume(path: &Path, key: &str, start: &str, seconds: &str) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-ss", start, "-t", seconds, "-i"])
        .arg(path)
        .args(["-af", "volumedetect", "-f", "null", "-"])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    let value = log.split(key).nth(1).and_then(|rest| rest.split_whitespace().next());
    value.and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("no {key} {log}"))
}

#[test]
fn normalization_applies_the_same_gain_to_a_quiet_intro_and_to_the_music() {
    let dir = work_dir("gain");
    let input = dir.join("rip.wav");
    // Faint surface noise, then quiet material: what a vinyl rip looks like. White noise,
    // so that the high-pass filter leaves its level alone.
    ffmpeg(
        &[
            "-f", "lavfi", "-i", "anoisesrc=color=white:amplitude=0.004:duration=2:sample_rate=44100",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=8:sample_rate=44100",
            "-filter_complex", "[1:a]volume=-6dB[music];[0:a][music]concat=n=2:v=0:a=1",
        ],
        &input,
    );

    for high_pass in [false, true] {
        let output = dir.join(format!("normalized-{high_pass}.wav"));
        normalize_audio_file(input.to_str().unwrap(), output.to_str().unwrap(), high_pass, None, None)
            .unwrap();

        let gain = |start, seconds| volume(&output, "mean_volume:", start, seconds) - volume(&input, "mean_volume:", start, seconds);
        let (intro, music) = (gain("0", "1.8"), gain("3", "6"));
        assert!((intro - music).abs() < 0.5, "high pass {high_pass}: intro {intro} dB, music {music} dB");
        let peak = volume(&output, "max_volume:", "0", "10");
        assert!((peak + 1.0).abs() < 0.3, "high pass {high_pass}: peak {peak} dB");
    }
    std::fs::remove_dir_all(dir).ok();
}

/// DAWs and FFmpeg tag WAV files with a RIFF INFO chunk, not with the ID3 tag WAV prefers.
#[test]
fn reads_the_tags_of_a_wav_file() {
    let dir = work_dir("wav-tags");
    let path = dir.join("tagged.wav");
    ffmpeg(
        &[
            "-f", "lavfi", "-i", "sine=duration=1",
            "-metadata", "artist=Demo Artist", "-metadata", "title=Night Drive",
        ],
        &path,
    );

    let tags = AudioMetadata::from_file(path.to_str().unwrap()).unwrap();

    assert_eq!(tags.artist.as_deref(), Some("Demo Artist"));
    assert_eq!(tags.title.as_deref(), Some("Night Drive"));
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn cancelling_stops_a_normalization_without_waiting_for_ffmpeg() {
    let dir = work_dir("normalize-cancel");
    // Far too long to normalize within the 10 s allowed below.
    let long = tone_of(&dir, 1800).to_string_lossy().into_owned();
    let out = dir.join("out");
    let cancel_soon = || {
        let token = CancellationToken::new();
        let cancel = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            cancel.cancel();
        });
        token
    };

    let started = Instant::now();
    let export = normalize_audio_files_with_export(
        vec![long.clone()], 1, false, None, None, Some(cancel_soon()),
    )
    .await
    .unwrap_err();
    let tools = normalize_audio_files_to_directory(
        vec![long], out.to_str().unwrap(), 1, false, true, None, Some(cancel_soon()),
    )
    .await
    .unwrap_err();

    assert!(export.to_string().contains("cancelled"), "{export}");
    assert!(tools.to_string().contains("cancelled"), "{tools}");
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0, "partial file left behind");
    std::fs::remove_dir_all(dir).ok();
}
