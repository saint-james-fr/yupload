# Yupload

A desktop app that turns audio files and a picture into videos, and uploads them to YouTube.

- **Front end**: Vue 3, Tailwind CSS
- **Back end**: Rust, [Tauri 2](https://tauri.app)
- **Video and audio**: FFmpeg, bundled with the app
- **Platforms**: macOS (Apple Silicon and Intel) and Windows are released; Linux can be built from source

## Features

### Create and upload
- Turn up to 100 tracks into videos at once, with your own picture, the cover in the file or a Discogs picture
- Three looks: blurred background, 16:9, or your own background
- Tracks from the same release are grouped: set the picture and the details once
- Title, description, tags, category, playlist, privacy and schedule for each video
- Fill the details from a Discogs release, with your own description template
- Prepare the next batch while one uploads; cancel one video or all of them

### Upload videos you already have
- The same details, Discogs search and progress, for existing video files

### Audio Tools
- Peak normalization: one constant gain per file, no compression or limiting
- Optional 30 Hz high-pass filter

### Accounts and history
- YouTube and Discogs sign-in in the browser; tokens are encrypted, with the key in the system keychain (on Linux, in a file only you can read)
- History of uploads, with the processing status from YouTube

## Setup

1. Install [Node.js](https://nodejs.org) 22, [Yarn 1](https://classic.yarnpkg.com), [Rust](https://rustup.rs) and
   [Git LFS](https://git-lfs.com), then fetch the bundled FFmpeg and the packages:
   ```bash
   git lfs pull
   yarn install
   ```

2. Create `.env` from the example and fill it in:
   ```bash
   cp .env.example .env
   ```
   - `YOUTUBE_CLIENT_ID`: Google OAuth client ID
   - `DISCOGS_CONSUMER_KEY` and `DISCOGS_CONSUMER_SECRET`: Discogs API keys

   In Google Cloud Console, create an OAuth client of type **Universal Windows Platform (UWP)**. The "Desktop app" type
   asks for a client secret even with PKCE, and Yupload does not use one. The keys are compiled into the app: never
   commit them.

3. Start the app:
   ```bash
   yarn tauri dev
   ```

`yarn verify` runs the checks: version, types, tests and `cargo check`. CI also runs `cargo clippy` and `cargo test` (`--workspace`).

### Trying uploads without YouTube

`yarn dev:fake-youtube` starts the app against a local stand-in for YouTube: sign-in, uploads,
playlists and processing status all answer from `scripts/fake-youtube.mjs`, and nothing is
published. The app runs under its own identifier and does not use the keychain, so the installed
app's account and history are untouched. Debug builds only. `FAKE_DELAY_MS` (default 5000) sets
how long each upload request takes.

## Project structure

```
src/                 Front end: it holds the batches and drives every flow
  views/             One file per screen
  composables/       State and actions
  components/        Reusable parts
  lib/               Functions without state
src-tauri/core/src/  Back end without a window (`yupload-core`): no Tauri here
  use_cases/         Video creation, upload, normalization
  headless/, bin/    Batches and program for a server with no display
  mcp/               Tools for agents
  infrastructure/    FFmpeg, YouTube, Discogs, images, stored tokens, logs
  domain/, utils/    Types and helpers
  host.rs            What the core asks of the program that runs it
src-tauri/src/       Desktop app
  commands/          What the window can call
  mcp/               Server for agents, and its link to the window
scripts/             Version scripts and the local stand-in for YouTube
```

## Usage

### With an agent (MCP)

Yupload can be driven by an AI agent on the same computer. It is off by default.

1. In **Settings > General > Agent access**, turn on **Allow agents to connect**.
2. Copy the command shown there and run it (for Claude Code: `claude mcp add --transport http yupload ...`).
   Any MCP client that speaks Streamable HTTP works: the address is `http://127.0.0.1:47811/mcp`, with the
   header `Authorization: Bearer <token>`.
3. Keep the app open and ask: "Upload the rips in `~/Music/rips/night-drive`, as usual."

What "as usual" means comes from your preferences, your description template and the **Agent instructions**.

| The agent can | Tools |
|---|---|
| Read your settings and instructions, change preferences | `get_context`, `update_preferences` |
| Look at a folder, search Discogs, look at a frame | `inspect_folder`, `search_discogs`, `get_discogs_release`, `get_discogs_list`, `preview_image` |
| Prepare, start, follow and cancel batches | `create_batch`, `update_batch`, `start_batch`, `get_batch`, `cancel_batch` |
| Normalize audio, read and refresh the history | `normalize_audio`, `get_history`, `sync_history` |

**Publishing.** When an agent starts a batch, Yupload asks you in the app (default), allows private unscheduled
videos only, or publishes without asking: you choose in Settings, and the agent cannot change it. A batch you
prepared yourself always needs your approval.

The agent cannot connect or disconnect accounts, read OAuth tokens or clear your data. Access from another machine
over the network is not supported.

### On a server with no display

`yupload-headless` is Yupload without a window: an MCP server on standard input and output, with the
same tools. It needs FFmpeg (beside the program, as in `binaries/`, or in `PATH`) and no graphical
session. It is built from source, with the same `.env` as the app:

```bash
cargo build --release -p yupload-core --manifest-path src-tauri/Cargo.toml
```

1. Sign in once: `yupload-headless connect youtube`, and `connect discogs` if wanted. It prints the page to
   open. For a remote machine, it also prints the `ssh -L` command to run on your computer first.
2. Add it to your MCP client, here over SSH:
   ```bash
   claude mcp add yupload -- ssh my-server yupload-headless mcp --publishing private
   ```

Nobody can approve a publication there, so `--publishing` decides: `ask` (default) publishes nothing,
`private` allows private unscheduled videos, `allowed` everything. The agent cannot change it. Without
`--publishing`, the setting saved by the desktop app in the same data folder applies: if agents may publish
there without asking, they may here too.

When the client leaves, or the program is asked to stop (`SIGINT`, `SIGTERM`, `SIGHUP`), what is running or
queued is finished first; drafts are lost. A second signal stops at once, and `SIGKILL` cannot be waited
for. A signal sent to the whole process group, as `systemctl stop` does by default, also stops FFmpeg: set
`KillMode=mixed` in a service.

Settings, accounts and history are in the desktop app's data folder, or in `--data-dir`. Run one of them at
a time on the same folder.

## Releasing

The version lives in `VERSION`; `yarn sync:version` updates every manifest and `yarn check:version` catches drift.
Pushing a `v<VERSION>` tag runs the `Release` workflow and publishes the GitHub Release. A manual dispatch or the
nightly run rehearses every job without publishing. See [doc/RELEASING.md](./doc/RELEASING.md).

## Technical details

- **Video**: MP4, H.264 and AAC, 1920x1080 by default, 2 frames per second since the picture is still
- **Normalization**: true peak at -1 dBTP; the file keeps its format, at 44.1 kHz in stereo
- **YouTube**: Data API v3, OAuth 2.0 with PKCE, resumable uploads
- **Discogs**: API v2, OAuth 1.0a
- **FFmpeg**: see [doc/FFMPEG_BUNDLING.md](./doc/FFMPEG_BUNDLING.md)
