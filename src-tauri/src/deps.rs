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
        ytdlp: which("yt-dlp"),
        ffmpeg: which("ffmpeg") && which("ffprobe"),
        aria2: which("aria2c"),
        os: std::env::consts::OS.into(),
    }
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
            let pkgs = missing.iter().map(|m| if *m == "aria2c" { "aria2" } else { m });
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
    fn nothing_missing() {
        assert!(install_commands("windows", None, &[]).is_empty());
    }

    #[test]
    fn update_tries_self_update_first() {
        assert_eq!(update_commands("macos")[0], v(&["yt-dlp", "-U"]));
        assert_eq!(update_commands("macos")[1], v(&["brew", "upgrade", "yt-dlp"]));
    }
}
