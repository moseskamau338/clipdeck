# YouTube Presentation Downloader Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cross-platform Tauri 2 desktop app that downloads public YouTube videos/playlists as PowerPoint/Keynote-safe MP4 (H.264+AAC, faststart) or audio (M4A/MP3), fast.

**Architecture:** Rust backend wraps `yt-dlp`/`ffmpeg`/`ffprobe` child processes, split into pure, unit-tested modules (args, progress, media, deps) plus a thin Tauri `commands.rs`. Vanilla HTML/CSS/JS frontend in `ui/` talks to it via `invoke` and `progress` events.

**Tech Stack:** Rust (stable), Tauri 2 (`tauri`, `tauri-plugin-dialog`, `tauri-plugin-opener`), serde/serde_json, tokio (process), dirs; yt-dlp, ffmpeg, aria2c.

**Spec:** `docs/superpowers/specs/2026-12-24-youtube-downloader-design.md`

## Global Constraints

- Platforms: Windows (winget), macOS (Homebrew), Linux (apt / dnf / pacman auto-detected).
- Video output: MP4, H.264 (`yuv420p`) + AAC, `-movflags +faststart`.
- Resolutions: Best, 2160, 1440, 1080, 720, 480, 360. Audio formats: m4a, mp3.
- Video format selector: `bv*[vcodec^=avc1][height<=H]+ba[ext=m4a]/b[vcodec^=avc1][height<=H]/bv*[height<=H]+ba/b[height<=H]` (drop `[height<=H]` for Best).
- Speed: `-N 8`; with aria2c: `--downloader aria2c --downloader-args "aria2c:-x16 -s16 -k1M"`.
- Output template: `%(title).150B [%(id)s].%(ext)s` with `--windows-filenames`.
- Transcode encoder preference: `h264_nvenc`, `h264_qsv`, `h264_videotoolbox`, `h264_amf`, fallback `libx264 -preset veryfast -crf 20`.
- Items download sequentially. Out of scope: subtitles, trimming, cookies/login.
- Commits: no Co-authored-by trailer.

## Review Focus

- URL with both `v=` and `list=` → fetched as given (yt-dlp returns the playlist); UI shows entries with only the `v=` entry pre-checked. Test in Task 3: `parse_info` on playlist JSON returns Playlist; video JSON returns Video.
- Playlist entries with null/deleted titles (`[Private video]`, missing `duration`) → listed without crashing. Test in Task 3 (`parse_info_tolerates_missing_fields`).
- Progress lines that are not our template (warnings, ffmpeg lines, `NA` speed/eta) → ignored or parsed with `None`, never panic. Test in Task 3.
- Hardware encoder listed by ffmpeg but failing at runtime (no GPU) → fall through to next encoder, finally libx264. Covered in Task 4 by `encoder_candidates` ordering + runtime loop.
- Titles with emoji/slashes/colons on Windows → `--windows-filenames` and final path taken from yt-dlp `after_move:filepath` print, not reconstructed. Test in Task 2 asserts `--print after_move:filepath` present.

---

### Task 1: Scaffold Tauri app + setup scripts

**Files:**
- Create: `scripts/setup.ps1`, `scripts/setup.sh`, `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`, `src-tauri/icons/*`, `ui/index.html`
- Modify: `.gitignore`

**Interfaces:**
- Produces: `lib.rs` with `pub fn run()` registering plugins dialog + opener and module declarations `args, progress, media, deps, commands`.

- [ ] Step 1: `setup.ps1` installs via winget (idempotent, skip if on PATH): `Rustlang.Rustup`, `yt-dlp.yt-dlp`, `Gyan.FFmpeg`, `aria2.aria2`, `Microsoft.EdgeWebView2Runtime`; then `cargo install tauri-cli --version ^2 --locked` if `cargo tauri` missing. `setup.sh` does the same with brew (`rustup`/`yt-dlp ffmpeg aria2`) or Linux package manager (webkit2gtk-4.1, libayatana-appindicator / librsvg, build-essential, yt-dlp, ffmpeg, aria2) + rustup.
- [ ] Step 2: Run `scripts\setup.ps1`. Expected: `cargo --version`, `yt-dlp --version`, `cargo tauri --version` succeed.
- [ ] Step 3: Tauri config: productName "Clipdeck", identifier `dev.clipdeck.app`, `frontendDist: "../ui"`, window 980x720 min 760x560. Generate icons with `cargo tauri icon` from a generated source PNG.
- [ ] Step 4: `cargo build` in `src-tauri`. Expected: success.
- [ ] Step 5: Commit `chore: scaffold Tauri app and setup scripts`.

### Task 2: yt-dlp argument builder (`src-tauri/src/args.rs`)

**Interfaces:**
- Produces:
  - `#[derive(Deserialize, Clone)] #[serde(rename_all="lowercase")] pub enum Mode { Video, Audio }`
  - `#[derive(Deserialize, Clone)] pub struct Job { pub url: String, pub mode: Mode, pub height: Option<u32>, pub audio_format: String, pub out_dir: String }`
  - `pub fn video_format(height: Option<u32>) -> String`
  - `pub fn build_download_args(job: &Job, has_aria2: bool) -> Vec<String>`
  - `pub const PROGRESS_PREFIX: &str = "CDPROG";`

- [ ] Step 1: Tests: `video_format(Some(1080))` equals the Global selector with H=1080; `video_format(None)` has no `height`. Video job args contain `--merge-output-format mp4`, `-N 8`, `--no-playlist`, `--newline`, `--windows-filenames`, `--print after_move:filepath`, `Merger+ffmpeg:-movflags +faststart`, `-P <out_dir>`, URL last. Audio mp3 job contains `-x`, `--audio-format mp3`, `--audio-quality 0`, no `--merge-output-format`. `has_aria2=true` adds `--downloader aria2c`; false does not.
- [ ] Step 2: `cargo test args` → FAIL. Step 3: implement. `--progress-template` value: `download:CDPROG|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s`. Step 4: PASS. Step 5: commit `feat: yt-dlp argument builder`.

### Task 3: Info + progress parsing (`src-tauri/src/progress.rs`)

**Interfaces:**
- Produces:
  - `#[derive(Serialize)] pub struct Entry { id: String, title: String, url: String, duration: Option<f64>, thumbnail: Option<String> }`
  - `#[derive(Serialize)] #[serde(tag="kind", rename_all="lowercase")] pub enum Info { Video { entry: Entry, channel: Option<String> }, Playlist { title: String, entries: Vec<Entry> } }`
  - `pub fn parse_info(json: &serde_json::Value) -> Result<Info, String>`
  - `#[derive(Serialize, Debug, PartialEq)] pub struct Progress { percent: Option<f64>, speed: Option<String>, eta: Option<String> }`
  - `pub fn parse_progress(line: &str) -> Option<Progress>`

- [ ] Step 1: Tests: `parse_progress("CDPROG|  42.5%|3.20MiB/s|00:12")` → percent 42.5, speed "3.20MiB/s", eta "00:12"; `"CDPROG|N/A|N/A|N/A"`/`NA` → all None but Some(Progress); `"[youtube] foo"` → None. `parse_info` on `{"_type":"playlist","title":"P","entries":[{"id":"a","title":"A"},{"id":"b"}]}` → Playlist with 2 entries, entry url `https://www.youtube.com/watch?v=a`, missing title → `"(untitled)"`. Video JSON `{"id":"x","title":"X","duration":12.0,"thumbnail":"t","channel":"C","webpage_url":"u"}` → Video.
- [ ] Steps 2–5: fail, implement, pass, commit `feat: parse yt-dlp info and progress`.

### Task 4: Media checks / transcode (`src-tauri/src/media.rs`)

**Interfaces:**
- Produces:
  - `pub fn needs_transcode(vcodec: &str, acodec: &str) -> bool` (true unless vcodec=="h264" && acodec in {"aac",""})
  - `pub fn encoder_candidates(ffmpeg_encoders_output: &str) -> Vec<&'static str>` (preference order, filtered by presence, always ends with `libx264`)
  - `pub fn transcode_args(input: &str, output: &str, encoder: &str) -> Vec<String>`
  - `pub async fn ensure_compatible(path: &Path, emit: impl Fn(&str)) -> Result<PathBuf, String>` — ffprobe codecs; if needed, try each candidate writing `<stem>.h264.tmp.mp4`, on success replace original (final name `<stem>.mp4`).

- [ ] Step 1: Tests: `needs_transcode("vp9","opus")` true; `("h264","aac")` false; `("h264","opus")` true. `encoder_candidates(" V....D h264_nvenc ...\n V....D libx264 ...")` == `["h264_nvenc","libx264"]`. `transcode_args(...,"libx264")` contains `-preset veryfast -crf 20 -pix_fmt yuv420p -c:a aac -b:a 192k -movflags +faststart`; for `h264_nvenc` no `-crf`, has `-b:v 8M`.
- [ ] Steps 2–5: fail, implement, pass, commit `feat: ensure PowerPoint-compatible codecs`.

### Task 5: Dependency management (`src-tauri/src/deps.rs`)

**Interfaces:**
- Produces:
  - `#[derive(Serialize)] pub struct DepStatus { ytdlp: bool, ffmpeg: bool, aria2: bool, os: String }`
  - `pub fn which(bin: &str) -> bool` (via `which` crate)
  - `pub fn install_commands(os: &str, linux_pm: Option<&str>, missing: &[&str]) -> Vec<Vec<String>>`
  - `pub fn update_commands(os: &str) -> Vec<Vec<String>>` (`yt-dlp -U`, fallback pm upgrade)
- Also: on Windows after winget install, refresh PATH for the process from registry (Machine+User `Path`) so new tools are found without restart.

- [ ] Step 1: Tests: windows + `["yt-dlp","ffmpeg"]` → `winget install -e --id yt-dlp.yt-dlp --accept-source-agreements --accept-package-agreements` and same for `Gyan.FFmpeg`; macos → `brew install yt-dlp ffmpeg`; linux apt → `pkexec apt-get install -y yt-dlp ffmpeg`; empty missing → empty vec.
- [ ] Steps 2–5: fail, implement, pass, commit `feat: dependency detection and install`.

### Task 6: Tauri commands (`src-tauri/src/commands.rs`)

**Interfaces:**
- Consumes: Tasks 2–5.
- Produces (invoke names): `check_deps() -> DepStatus`, `install_deps() -> Result<String,String>`, `update_ytdlp() -> Result<String,String>`, `fetch_info(url) -> Result<Info,String>` (`yt-dlp -J --flat-playlist`), `start_download(id: String, job: Job) -> Result<String,String>` (returns final path), `cancel_download(id)`, `default_dir() -> String`, `reveal(path)`.
- Event `progress` payload: `{ id, stage: "downloading"|"converting"|"done"|"error", percent, speed, eta, message }`.
- State: `Mutex<HashMap<String, u32 /*pid*/>>`; cancel kills process tree (`taskkill /T /F` on Windows, `kill` otherwise). Spawn with `CREATE_NO_WINDOW` on Windows.

- [ ] Step 1: Implement; `cargo build` → success; `cargo test` → all prior tests pass.
- [ ] Step 2: Commit `feat: Tauri commands for fetch/download/cancel`.

### Task 7: UI (`ui/index.html`, `ui/styles.css`, `ui/app.js`)

Distinctive but simple: warm off-black canvas, cream text, single accent (signal orange), editorial serif display heading + mono metadata, generous spacing, segmented controls for mode/resolution, queue cards with thin progress rules. Light/dark via `prefers-color-scheme`.

- [ ] Step 1: Build markup: header, dep banner, URL bar + Fetch, preview (video card or playlist checklist w/ select all), options (mode segmented, resolution segmented / audio format), folder picker (dialog plugin), Download, queue list.
- [ ] Step 2: `app.js` uses `window.__TAURI__.core.invoke` / `event.listen`; sequential queue; localStorage for folder/mode/height.
- [ ] Step 3: `cargo tauri dev`; manually: fetch a short public video, download 720p → file plays; `ffprobe` shows h264/aac.
- [ ] Step 4: Commit `feat: UI`.

### Task 8: README

- [ ] Step 1: README: what it does, setup (`scripts\setup.ps1` / `scripts/setup.sh`), run (`cargo tauri dev`), build (`cargo tauri build`), format notes, legal note (public videos, respect ToS/copyright).
- [ ] Step 2: Commit `docs: README`.

### Task 9 (added 2026-12-24 at user request): Convert existing local videos

- Backend command `convert_file(id, path, out_dir: Option<String>) -> Result<String,String>`: probes with ffprobe, re-encodes to H.264/AAC (or remuxes when already compatible) into `<stem> (converted).mp4` (`.m4a` for audio-only input). Never overwrites the source.
- UI: "Convert" tab with file picker (multi-select) + drag-and-drop; items join the same queue with progress from `ffmpeg -progress pipe:1`.
- Tests: probe parsing, ffmpeg arg building (copy vs encode vs audio-only), ffmpeg progress parsing, output naming.
