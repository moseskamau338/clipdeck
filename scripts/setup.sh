#!/usr/bin/env bash
# Installs everything needed to build and run Clipdeck on macOS / Linux.
set -euo pipefail

has() { command -v "$1" >/dev/null 2>&1; }

case "$(uname -s)" in
  Darwin)
    has brew || { echo "Homebrew is required: https://brew.sh"; exit 1; }
    xcode-select -p >/dev/null 2>&1 || xcode-select --install || true
    brew install yt-dlp ffmpeg aria2 deno
    ;;
  Linux)
    if has apt-get; then
      sudo apt-get update
      sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev \
        libssl-dev libayatana-appindicator3-dev librsvg2-dev ffmpeg aria2 python3-pip pipx
      has yt-dlp || pipx install yt-dlp || sudo apt-get install -y yt-dlp
    elif has dnf; then
      sudo dnf install -y webkit2gtk4.1-devel openssl-devel curl wget file libxdo-devel \
        libappindicator-gtk3-devel librsvg2-devel ffmpeg aria2 yt-dlp
      sudo dnf group install -y "c-development" || sudo dnf groupinstall -y "Development Tools"
    elif has pacman; then
      sudo pacman -Syu --needed --noconfirm webkit2gtk-4.1 base-devel curl wget file openssl \
        appmenu-gtk-module libappindicator-gtk3 librsvg xdotool ffmpeg aria2 yt-dlp
    else
      echo "Unsupported package manager. Install: webkit2gtk-4.1, ffmpeg, aria2, yt-dlp"; exit 1
    fi
    ;;
  *) echo "Unsupported OS"; exit 1 ;;
esac

# yt-dlp needs a JavaScript runtime for YouTube.
has deno || curl -fsSL https://deno.land/install.sh | sh -s -- -y

if ! has cargo; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

cargo tauri --version >/dev/null 2>&1 || cargo install tauri-cli --version '^2' --locked

echo
echo "All set. Run:  cd src-tauri && cargo tauri dev"
