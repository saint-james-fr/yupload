//! Runs real FFmpeg through the normalization and video creation code paths.
//! Uses `ffmpeg` from PATH: CI puts the bundled binary of each platform there.

#![allow(clippy::disallowed_methods)] // test process, no window to hide

use std::path::{Path, PathBuf};
use std::process::Command;
use yupload_lib::domain::models::{VideoConfig, VideoRequest};
use yupload_lib::domain::traits::VideoCreator;
use yupload_lib::infrastructure::audio_normalizer::normalize_audio_file;
use yupload_lib::infrastructure::VideoCreatorImpl;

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
    let path = dir.join("tone.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=440:duration=3"], &path);
    path
}

#[test]
fn normalizes_a_track() {
    let dir = work_dir("normalize");
    let input = tone(&dir);
    for ext in ["wav", "mp3", "flac"] {
        let output = dir.join(format!("normalized.{ext}"));
        normalize_audio_file(input.to_str().unwrap(), output.to_str().unwrap(), true, None)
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
    let audio = tone(&dir);
    let image = dir.join("cover.jpg");
    ffmpeg(&["-f", "lavfi", "-i", "color=c=red:s=1920x1080", "-frames:v", "1"], &image);

    let request = VideoRequest {
        image_path: Some(image.to_string_lossy().into_owned()),
        audio_paths: vec![audio.to_string_lossy().into_owned()],
        output_path: dir.to_string_lossy().into_owned(),
        config: VideoConfig { width: 1920, height: 1080, fps: 30 },
        image_url: None,
        image_style: None,
        fit_mode: None,
        background_path: None,
        background_url: None,
        background_predefined_id: None,
        title: "Smoke test".into(),
    };
    let video = VideoCreatorImpl.create_video(&request, None, None).unwrap();

    let info = probe(Path::new(&video));
    assert!(info.contains("Video: h264"), "{info}");
    assert!(info.contains("1920x1080"), "{info}");
    assert!(info.contains("Audio: aac"), "{info}");
    std::fs::remove_dir_all(dir).ok();
}
