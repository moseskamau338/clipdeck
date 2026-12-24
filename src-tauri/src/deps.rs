use serde::Serialize;

#[derive(Serialize)]
pub struct DepStatus {
    pub ytdlp: bool,
    pub ffmpeg: bool,
    pub aria2: bool,
    pub os: String,
}

pub fn which(bin: &str) -> bool {
    which::which(bin).is_ok()
}

pub fn status() -> DepStatus {
    DepStatus {
        // yt-dlp needs a JS runtime (deno) to unlock YouTube's formats.
        ytdlp: which("yt-dlp") && which("deno"),
        ffmpeg: which("ffmpeg") && which("ffprobe"),
        aria2: which("aria2c"),
        os: std::env::consts::OS.into(),
    }
}

/// Where Clipdeck keeps its own copies of the tools (no admin rights needed).
pub fn tools_dir() -> std::path::PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Clipdeck")
        .join("bin")
}

/// A portable binary download. Non-archives are saved as `bins[0]`.
#[derive(Debug, PartialEq)]
pub struct Fetch {
    pub url: String,
    pub bins: Vec<String>,
}

impl Fetch {
    pub fn is_archive(&self) -> bool {
        self.url.ends_with(".zip") || self.url.ends_with(".tar.xz")
    }
}

/// `missing` uses binary names: "yt-dlp", "ffmpeg", "deno", "aria2c".
pub fn portable_downloads(os: &str, arch: &str, missing: &[&str]) -> Vec<Fetch> {
    const YTDLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
    const BTBN: &str = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/";
    const DENO: &str = "https://github.com/denoland/deno/releases/latest/download/";
    let arm = arch == "aarch64";
    let exe = if os == "windows" { ".exe" } else { "" };
    let f = |url: String, bins: &[&str]| Fetch { url, bins: bins.iter().map(|b| format!("{b}{exe}")).collect() };
    let mut out = vec![];
    for m in missing {
        match (*m, os) {
            ("yt-dlp", "windows") => out.push(f(format!("{YTDLP}yt-dlp.exe"), &["yt-dlp"])),
            ("yt-dlp", "macos") => out.push(f(format!("{YTDLP}yt-dlp_macos"), &["yt-dlp"])),
            ("yt-dlp", _) => out.push(f(format!("{YTDLP}yt-dlp_linux{}", if arm { "_aarch64" } else { "" }), &["yt-dlp"])),
            ("ffmpeg", "windows") => out.push(f(format!("{BTBN}ffmpeg-master-latest-win64-gpl.zip"), &["ffmpeg", "ffprobe"])),
            ("ffmpeg", "macos") => {
                let a = if arm { "arm64" } else { "amd64" };
                for b in ["ffmpeg", "ffprobe"] {
                    out.push(f(format!("https://ffmpeg.martin-riedl.de/redirect/latest/macos/{a}/release/{b}.zip"), &[b]));
                }
            }
            ("ffmpeg", _) => out.push(f(format!("{BTBN}ffmpeg-master-latest-linux{}-gpl.tar.xz", if arm { "arm64" } else { "64" }), &["ffmpeg", "ffprobe"])),
            ("deno", _) => {
                let target = match os {
                    "windows" => "x86_64-pc-windows-msvc".to_string(),
                    "macos" => format!("{}-apple-darwin", if arm { "aarch64" } else { "x86_64" }),
                    _ => format!("{}-unknown-linux-gnu", if arm { "aarch64" } else { "x86_64" }),
                };
                out.push(f(format!("{DENO}deno-{target}.zip"), &["deno"]));
            }
            ("aria2c", "windows") => out.push(f(
                "https://github.com/aria2/aria2/releases/download/release-1.37.0/aria2-1.37.0-win-64bit-build1.zip".into(),
                &["aria2c"],
            )),
            _ => {}
        }
    }
    out
}

pub fn linux_pm() -> Option<&'static str> {
    ["apt-get", "dnf", "pacman"].into_iter().find(|p| which(p))
}

fn v(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| s.to_string()).collect()
}

/// `missing` uses binary names: "yt-dlp", "ffmpeg", "aria2c".
pub fn install_commands(os: &str, linux_pm: Option<&str>, missing: &[&str]) -> Vec<Vec<String>> {
    if missing.is_empty() {
        return vec![];
    }
    match os {
        "windows" => missing
            .iter()
            .map(|m| {
                let id = match *m {
                    "yt-dlp" => "yt-dlp.yt-dlp",
                    "ffmpeg" => "Gyan.FFmpeg",
                    "deno" => "DenoLand.Deno",
                    _ => "aria2.aria2",
                };
                v(&["winget", "install", "-e", "--id", id, "--accept-source-agreements", "--accept-package-agreements", "--silent"])
            })
            .collect(),
        "macos" => {
            let mut c = v(&["brew", "install"]);
            c.extend(missing.iter().map(|m| if *m == "aria2c" { "aria2".into() } else { m.to_string() }));
            vec![c]
        }
        _ => {
            let pkgs = missing.iter().filter(|m| **m != "deno").map(|m| if *m == "aria2c" { "aria2" } else { m });
            let mut c = match linux_pm {
                Some("dnf") => v(&["pkexec", "dnf", "install", "-y"]),
                Some("pacman") => v(&["pkexec", "pacman", "-S", "--needed", "--noconfirm"]),
                _ => v(&["pkexec", "apt-get", "install", "-y"]),
            };
            c.extend(pkgs.map(str::to_string));
            vec![c]
        }
    }
}

/// Tried in order until one succeeds.
pub fn update_commands(os: &str) -> Vec<Vec<String>> {
    let mut cmds = vec![v(&["yt-dlp", "-U"])];
    match os {
        "windows" => cmds.push(v(&["winget", "upgrade", "-e", "--id", "yt-dlp.yt-dlp", "--accept-source-agreements", "--accept-package-agreements", "--silent"])),
        "macos" => cmds.push(v(&["brew", "upgrade", "yt-dlp"])),
        _ => cmds.push(v(&["pipx", "upgrade", "yt-dlp"])),
    }
    cmds
}

/// GUI-launched apps often get a minimal PATH; add the usual tool locations.
pub fn refresh_path() {
    let cur = std::env::var("PATH").unwrap_or_default();
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut extra: Vec<String> = vec![];
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for scope in ["Machine", "User"] {
            if let Ok(o) = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &format!("[Environment]::GetEnvironmentVariable('Path','{scope}')")])
                .creation_flags(0x0800_0000)
                .output()
            {
                extra.push(String::from_utf8_lossy(&o.stdout).trim().to_string());
            }
        }
        if let Some(local) = dirs::data_local_dir() {
            extra.push(local.join("Microsoft\\WinGet\\Links").display().to_string());
        }
    }
    #[cfg(not(windows))]
    {
        extra.extend(["/opt/homebrew/bin".into(), "/usr/local/bin".into()]);
        if let Some(h) = dirs::home_dir() {
            extra.push(h.join(".local/bin").display().to_string());
        }
    }
    let mut parts: Vec<String> = cur.split(sep).map(str::to_string).collect();
    let tools = tools_dir().display().to_string();
    if !parts.iter().any(|p| p.eq_ignore_ascii_case(&tools)) {
        parts.insert(0, tools);
    }
    for e in extra.iter().flat_map(|e| e.split(sep)) {
        if !e.is_empty() && !parts.iter().any(|p| p.eq_ignore_ascii_case(e)) {
            parts.push(e.to_string());
        }
    }
    std::env::set_var("PATH", parts.join(sep));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_uses_winget_ids() {
        let c = install_commands("windows", None, &["yt-dlp", "ffmpeg"]);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0][..5], v(&["winget", "install", "-e", "--id", "yt-dlp.yt-dlp"])[..]);
        assert!(c[0].contains(&"--accept-package-agreements".into()));
        assert_eq!(c[1][4], "Gyan.FFmpeg");
    }

    #[test]
    fn macos_uses_brew() {
        assert_eq!(install_commands("macos", None, &["yt-dlp", "ffmpeg", "aria2c"]), vec![v(&["brew", "install", "yt-dlp", "ffmpeg", "aria2"])]);
    }

    #[test]
    fn linux_package_managers() {
        assert_eq!(install_commands("linux", Some("apt-get"), &["yt-dlp", "ffmpeg"]), vec![v(&["pkexec", "apt-get", "install", "-y", "yt-dlp", "ffmpeg"])]);
        assert_eq!(install_commands("linux", Some("pacman"), &["ffmpeg"])[0][1], "pacman");
        assert_eq!(install_commands("linux", Some("dnf"), &["ffmpeg"])[0][1], "dnf");
    }

    #[test]
    fn windows_portable_downloads() {
        let f = portable_downloads("windows", "x86_64", &["yt-dlp", "ffmpeg", "deno", "aria2c"]);
        assert_eq!(f.len(), 4);
        assert!(f[0].url.ends_with("/yt-dlp.exe"));
        assert_eq!(f[0].bins, vec!["yt-dlp.exe"]);
        assert!(f[1].url.ends_with("ffmpeg-master-latest-win64-gpl.zip"));
        assert_eq!(f[1].bins, vec!["ffmpeg.exe", "ffprobe.exe"]);
        assert!(f[2].url.ends_with("deno-x86_64-pc-windows-msvc.zip"));
        assert_eq!(f[3].bins, vec!["aria2c.exe"]);
    }

    #[test]
    fn macos_portable_downloads_rename_and_split_ffprobe() {
        let f = portable_downloads("macos", "aarch64", &["yt-dlp", "ffmpeg", "deno", "aria2c"]);
        assert!(f[0].url.ends_with("/yt-dlp_macos"));
        assert_eq!(f[0].bins, vec!["yt-dlp"]);
        assert!(f[1].url.contains("/macos/arm64/") && f[1].url.ends_with("ffmpeg.zip"));
        assert!(f[2].url.contains("/macos/arm64/") && f[2].url.ends_with("ffprobe.zip"));
        assert!(f[3].url.ends_with("deno-aarch64-apple-darwin.zip"));
        assert_eq!(f.len(), 4, "no portable aria2 on macOS");
        assert!(portable_downloads("macos", "x86_64", &["ffmpeg"])[0].url.contains("/macos/amd64/"));
    }

    #[test]
    fn linux_portable_downloads_follow_arch() {
        let f = portable_downloads("linux", "aarch64", &["yt-dlp", "ffmpeg", "deno"]);
        assert!(f[0].url.ends_with("/yt-dlp_linux_aarch64"));
        assert!(f[1].url.ends_with("linuxarm64-gpl.tar.xz"));
        assert_eq!(f[1].bins, vec!["ffmpeg", "ffprobe"]);
        assert!(f[2].url.ends_with("deno-aarch64-unknown-linux-gnu.zip"));
        assert!(portable_downloads("linux", "x86_64", &["yt-dlp"])[0].url.ends_with("/yt-dlp_linux"));
    }

    #[test]
    fn archives_are_detected() {
        assert!(Fetch { url: "x/a.zip".into(), bins: vec![] }.is_archive());
        assert!(Fetch { url: "x/a.tar.xz".into(), bins: vec![] }.is_archive());
        assert!(!Fetch { url: "x/yt-dlp_macos".into(), bins: vec![] }.is_archive());
    }

    #[test]
    fn nothing_missing() {
        assert!(install_commands("windows", None, &[]).is_empty());
    }

    #[test]
    fn update_tries_self_update_first() {
        assert_eq!(update_commands("macos")[0], v(&["yt-dlp", "-U"]));
        assert_eq!(update_commands("macos")[1], v(&["brew", "upgrade", "yt-dlp"]));
    }
}
