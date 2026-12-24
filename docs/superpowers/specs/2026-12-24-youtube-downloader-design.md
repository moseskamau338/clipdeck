# YouTube Downloader for Presentations — Design

## Goal
A small cross-platform (Windows, macOS, Linux) desktop app that downloads publicly
available YouTube videos/audio quickly and outputs files that insert cleanly into
PowerPoint and Keynote.

## Stack
- **Tauri 2** — Rust backend, vanilla HTML/CSS/JS frontend (`ui/`), no framework.
- **yt-dlp** — extraction/downloading (child process).
- **ffmpeg** — merging, faststart remux, fallback H.264 transcoding.
- **aria2c** — optional external downloader for extra speed.

## Layout
```
src-tauri/        Rust backend (commands, deps, ytdlp args, progress parsing)
ui/               index.html, styles.css, app.js
scripts/          setup.ps1 (Windows), setup.sh (macOS/Linux)
docs/             specs and plans
```

## Dependency handling
- **Setup scripts** install: Rust toolchain, Tauri platform prerequisites
  (WebView2 / webkit2gtk etc.), yt-dlp, ffmpeg, aria2c.
  - Windows: winget. macOS: Homebrew. Linux: apt, dnf or pacman (auto-detected).
- **App at runtime**: on launch checks `yt-dlp`, `ffmpeg`, `aria2c` on PATH.
  Missing required tools (yt-dlp, ffmpeg) → banner with "Install missing tools"
  button that runs the same package manager commands and re-checks.
- "Update yt-dlp" action runs `yt-dlp -U` (or the package manager upgrade when
  yt-dlp was installed by one and self-update is refused).

## Features / UI
Single window, simple but distinctive visual design.
1. URL input + **Fetch** → `yt-dlp -J --flat-playlist` metadata.
   - Single video: title, thumbnail, duration, channel.
   - Playlist: title + entry list with checkboxes (select all/none).
2. **Mode**: Video or Audio.
   - Video: resolution Best / 2160 / 1440 / 1080 / 720 / 480 / 360. Output MP4.
   - Audio: M4A (AAC) or MP3.
3. Output folder picker (default: system Downloads dir), remembered in localStorage.
4. **Download** → queue of items, each with progress bar, speed, ETA, status,
   Cancel. Completed items show "Show in folder".
5. Items download sequentially (each already uses parallel fragments).

## Format & speed logic
Video, target height `H` (none for Best):
- Format selector:
  `bv*[vcodec^=avc1][height<=H]+ba[ext=m4a]/b[vcodec^=avc1][height<=H]/bv*[height<=H]+ba/b[height<=H]`
- `--merge-output-format mp4`, `--postprocessor-args "Merger+ffmpeg:-movflags +faststart"`.
- After download, backend probes the file with ffprobe (ships with ffmpeg). If the
  video codec is not h264 or audio not aac, transcode with ffmpeg to H.264
  (yuv420p) + AAC, `-movflags +faststart`. Encoder choice: try `h264_nvenc`,
  `h264_qsv`, `h264_videotoolbox`, `h264_amf` (whichever `ffmpeg -encoders` lists
  and succeeds), falling back to `libx264 -preset veryfast -crf 20`.
- Audio: `-x --audio-format m4a|mp3 --audio-quality 0`.
- Speed: `-N 8` (concurrent fragments). If aria2c present:
  `--downloader aria2c --downloader-args "aria2c:-x16 -s16 -k1M"` for non-fragmented.
- Always: `--no-playlist` per item (playlist expanded in UI), `--newline`,
  `--progress-template` with a machine-parsable prefix, `--restrict-filenames`-like
  sanitizing via `-o "%(title).150B [%(id)s].%(ext)s"` + `--windows-filenames`.

## Backend commands (Tauri)
- `check_deps() -> DepStatus`
- `install_deps() -> Result<String>`
- `update_ytdlp() -> Result<String>`
- `fetch_info(url) -> Info` (video or playlist with entries)
- `start_download(job) -> job_id` — emits `progress` events `{id, percent, speed, eta, stage, message}`
- `cancel_download(job_id)`
- `reveal(path)` — open containing folder.

## Error handling
- yt-dlp/ffmpeg stderr tail surfaced on the failing item; extraction errors hint
  "try Update yt-dlp".
- Missing deps block Fetch/Download with explanation.

## Testing
- Rust unit tests: yt-dlp argument building (per mode/resolution/aria2c), progress
  line parsing, ffprobe codec decision.
- Manual smoke test: download a short public video; confirm h264/aac MP4 via ffprobe.

## Out of scope (YAGNI)
Subtitles, trimming, login/cookies, private videos, parallel multi-item downloads.
