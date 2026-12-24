# Clipdeck

A small desktop app (Windows, macOS, Linux) that turns YouTube links and local
video files into clips that **just work in PowerPoint and Keynote**.

- **Download**: paste a video or playlist link, choose video or audio-only, pick a
  resolution (Best, 4K, 1440, 1080, 720, 480 or 360) and an output folder.
- **Convert**: drop any MOV, MKV, WebM, AVI, HEVC or 10-bit file and get a
  presentation-safe copy. Originals are never modified.
- **Fast**: parallel fragment downloads (`-N 8`), plus aria2c when it's installed.
- **Correct format**: MP4 with H.264 (8-bit 4:2:0) + AAC, and
  `movflags +faststart`. If YouTube only offers VP9 or AV1 at the chosen
  resolution, Clipdeck re-encodes to H.264. It uses the GPU encoder when
  available (NVENC, QuickSync, VideoToolbox or AMF) and falls back to x264.
- Audio is saved as M4A (AAC) or MP3.

Built with [Tauri 2](https://tauri.app) (Rust), [yt-dlp](https://github.com/yt-dlp/yt-dlp),
[FFmpeg](https://ffmpeg.org) and, optionally, [aria2](https://aria2.github.io).

## Install (users)

Download the installer from [Releases](https://github.com/moseskamau338/clipdeck/releases)
and run it. On first launch, click **Install missing tools**. Clipdeck then
downloads portable copies of yt-dlp, Deno, FFmpeg and (on Windows) aria2 into
`%LOCALAPPDATA%\Clipdeck\bin` (macOS: `~/Library/Application Support/Clipdeck/bin`,
Linux: `~/.local/share/Clipdeck/bin`). This needs no admin rights. If a download
fails, it falls back to winget, Homebrew or apt/dnf/pacman.

The installers aren't code-signed yet, so Windows SmartScreen may warn you.
Choose **More info → Run anyway**.

## Setup (developers)

The setup scripts install everything you need: Rust, the platform's WebView
prerequisites, yt-dlp, FFmpeg, aria2 and the Tauri CLI.

```powershell
# Windows (PowerShell)
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
```

```bash
# macOS (Homebrew) / Linux (apt, dnf or pacman)
bash scripts/setup.sh
```

The app also checks for yt-dlp and FFmpeg when it starts. If either is missing,
it offers an **Install missing tools** button.

## Run / build

```bash
cd src-tauri
cargo tauri dev      # run in development
cargo tauri build    # build an installer in src-tauri/target/release/bundle
cargo test           # unit tests
```

## Tips

- If downloads start failing, click **Update yt-dlp**. YouTube changes often.
- **4K and 1440p:** YouTube usually serves these only as VP9 or AV1, so they
  are re-encoded. 1080p and below are usually native H.264, so they download
  without re-encoding and finish faster.

## Legal

Only download content you have the right to use. Respect YouTube's Terms of
Service and copyright.

## License

[Apache-2.0](LICENSE). yt-dlp, FFmpeg, Deno and aria2 are downloaded separately and keep their own licenses.

## Install with winget

```powershell
winget install MosesKamau.Clipdeck
```

This works once the package is accepted into [winget-pkgs](https://github.com/microsoft/winget-pkgs).
