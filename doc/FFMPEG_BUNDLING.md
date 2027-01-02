# Bundled FFmpeg

Yupload ships its own FFmpeg, so users install nothing. The binaries are static builds stored with Git LFS:

```
src-tauri/binaries/
├── macos/arm64/ffmpeg
├── macos/x86_64/ffmpeg
├── linux/x86_64/ffmpeg
└── windows/x86_64/ffmpeg.exe
```

After a clone, run `git lfs pull` to fetch them. A file of a few hundred bytes is an LFS pointer, not FFmpeg.

## What goes in each installer

Each platform bundles only its own folder, through `bundle.resources` in `src-tauri/tauri.macos.conf.json`,
`tauri.windows.conf.json` and `tauri.linux.conf.json`. The macOS app is universal and holds both macOS binaries.

## How the app finds it

`ffmpeg_path` in `src-tauri/core/src/utils/ffmpeg.rs` looks for `binaries/<os>/<arch>/ffmpeg` in the app resources. When there
is none (tests, a build made without the binaries, Linux on ARM), it uses the `ffmpeg` in `PATH`.

## Changing the version

1. Replace the binaries. Sources: [evermeet.cx](https://evermeet.cx/ffmpeg/) (macOS),
   [johnvansickle.com](https://johnvansickle.com/ffmpeg/) (Linux), [gyan.dev](https://www.gyan.dev/ffmpeg/builds/)
   (Windows, release build).
2. Run `cargo test --workspace` in `src-tauri` with the new binary first in `PATH`: `tests/ffmpeg_smoke.rs` encodes real files. CI does
   the same on macOS (arm64) and Windows.
