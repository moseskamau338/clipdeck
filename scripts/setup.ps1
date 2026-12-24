#Requires -Version 5.1
# Installs everything needed to build and run Clipdeck on Windows.
$ErrorActionPreference = 'Stop'

function Has($cmd) { [bool](Get-Command $cmd -ErrorAction SilentlyContinue) }

function Refresh-Path {
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' +
                [Environment]::GetEnvironmentVariable('Path', 'User') + ';' +
                "$env:USERPROFILE\.cargo\bin"
}

function WingetInstall($id) {
    Write-Host "==> Installing $id" -ForegroundColor Cyan
    winget install -e --id $id --accept-source-agreements --accept-package-agreements --silent
    if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne -1978335189) { # already installed
        Write-Warning "winget exited with $LASTEXITCODE for $id"
    }
}

if (-not (Has winget)) { throw 'winget is required (install "App Installer" from the Microsoft Store).' }

$tools = @(
    @{ cmd = 'yt-dlp'; id = 'yt-dlp.yt-dlp' },
    @{ cmd = 'ffmpeg'; id = 'Gyan.FFmpeg' },
    @{ cmd = 'aria2c'; id = 'aria2.aria2' },
    @{ cmd = 'rustup'; id = 'Rustlang.Rustup' }
)
foreach ($t in $tools) { if (-not (Has $t.cmd)) { WingetInstall $t.id } else { Write-Host "ok  $($t.cmd)" } }

$wv = Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -ErrorAction SilentlyContinue
if (-not $wv) { WingetInstall 'Microsoft.EdgeWebView2Runtime' }

Refresh-Path

if (-not (Has cargo)) { rustup default stable }

# MSVC build tools are needed by Rust on Windows.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$hasVc = (Test-Path $vswhere) -and (& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if (-not $hasVc) {
    Write-Host '==> Installing Visual Studio C++ Build Tools (this takes a while)' -ForegroundColor Cyan
    winget install -e --id Microsoft.VisualStudio.2022.BuildTools --accept-source-agreements --accept-package-agreements `
        --override '--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
}

cargo tauri --version 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Host '==> Installing tauri-cli' -ForegroundColor Cyan
    cargo install tauri-cli --version '^2' --locked
}

Write-Host "`nAll set. Run:  cd src-tauri; cargo tauri dev" -ForegroundColor Green
