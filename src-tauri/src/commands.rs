use crate::args::{build_download_args, Job, Mode, PROGRESS_PREFIX};
use crate::media::{self, Probe, VideoOut};
use crate::proc::{self, Jobs};
use crate::{deps, progress};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter, State};

#[derive(Serialize, Clone, Default)]
struct Ev<'a> {
    id: &'a str,
    stage: &'a str,
    percent: Option<f64>,
    speed: Option<String>,
    eta: Option<String>,
    message: Option<String>,
}

fn emit(app: &AppHandle, ev: Ev) {
    let _ = app.emit("progress", ev);
}

#[tauri::command]
pub fn check_deps() -> deps::DepStatus {
    deps::refresh_path();
    deps::status()
}

fn missing_tools() -> Vec<&'static str> {
    [("yt-dlp", "yt-dlp"), ("deno", "deno"), ("ffmpeg", "ffmpeg"), ("ffprobe", "ffmpeg"), ("aria2c", "aria2c")]
        .into_iter()
        .filter(|(bin, _)| !deps::which(bin))
        .map(|(_, tool)| tool)
        .fold(vec![], |mut v, t| {
            if !v.contains(&t) { v.push(t); }
            v
        })
}

fn system_tool(name: &str) -> String {
    // Use Windows' bundled bsdtar/curl (they handle .zip), not e.g. Git's GNU tar.
    if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        format!("{root}\\System32\\{name}.exe")
    } else {
        name.into()
    }
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_file(&p, name) { return Some(f); }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

async fn fetch_portable(f: &deps::Fetch, dest: &Path) -> Result<(), String> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("clipdeck-dl-{nanos}"));
    let extract = tmp.join("x");
    std::fs::create_dir_all(&extract).map_err(|e| e.to_string())?;
    let file = tmp.join(if f.url.ends_with(".tar.xz") { "pkg.tar.xz" } else if f.is_archive() { "pkg.zip" } else { "pkg" });
    let result = async {
        let file_s = file.display().to_string();
        proc::output(&system_tool("curl"), &["-fsSL", "--retry", "2", "-o", &file_s, &f.url]).await?;
        if f.is_archive() {
            proc::output(&system_tool("tar"), &["-xf", &file_s, "-C", &extract.display().to_string()]).await?;
        }
        for bin in &f.bins {
            let src = if f.is_archive() {
                find_file(&extract, bin).ok_or_else(|| format!("{bin} not found in {}", f.url))?
            } else {
                file.clone()
            };
            let to = dest.join(bin);
            std::fs::copy(&src, &to).map_err(|e| format!("{}: {e}", to.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755));
            }
        }
        Ok(())
    }
    .await;
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

#[tauri::command]
pub async fn install_deps() -> Result<deps::DepStatus, String> {
    deps::refresh_path();
    let dest = deps::tools_dir();
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let mut errors = vec![];
    for f in deps::portable_downloads(std::env::consts::OS, std::env::consts::ARCH, &missing_tools()) {
        if let Err(e) = fetch_portable(&f, &dest).await {
            errors.push(e);
        }
    }
    let missing = missing_tools();
    for cmd in deps::install_commands(std::env::consts::OS, deps::linux_pm(), &missing) {
        let args: Vec<&str> = cmd[1..].iter().map(String::as_str).collect();
        if let Err(e) = proc::output(&cmd[0], &args).await {
            errors.push(e);
        }
    }
    deps::refresh_path();
    let after = deps::status();
    if after.ytdlp && after.ffmpeg {
        Ok(after)
    } else {
        Err(format!("Some tools could not be installed automatically.\n{}", errors.join("\n")))
    }
}

#[tauri::command]
pub async fn update_ytdlp() -> Result<String, String> {
    let mut last = String::new();
    for cmd in deps::update_commands(std::env::consts::OS) {
        let args: Vec<&str> = cmd[1..].iter().map(String::as_str).collect();
        match proc::output(&cmd[0], &args).await {
            Ok(out) => return Ok(out.lines().last().unwrap_or("Updated").to_string()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[tauri::command]
pub async fn fetch_info(url: String) -> Result<progress::Info, String> {
    let out = proc::output("yt-dlp", &["-J", "--flat-playlist", "--no-warnings", "--", url.trim()]).await?;
    let json: serde_json::Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    progress::parse_info(&json)
}

#[tauri::command]
pub fn default_dir() -> String {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

#[tauri::command]
pub fn reveal(path: String) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cancel_job(id: String, jobs: State<'_, Jobs>) {
    jobs.cancel(&id);
}

#[tauri::command]
pub async fn start_download(app: AppHandle, jobs: State<'_, Jobs>, id: String, job: Job) -> Result<String, String> {
    let r = download(&app, &jobs, &id, &job).await;
    finish(&app, &jobs, &id, r)
}

#[tauri::command]
pub async fn convert_file(app: AppHandle, jobs: State<'_, Jobs>, id: String, path: String, out_dir: Option<String>) -> Result<String, String> {
    let r = convert(&app, &jobs, &id, Path::new(&path), out_dir.as_deref().map(Path::new)).await;
    finish(&app, &jobs, &id, r)
}

fn finish(app: &AppHandle, jobs: &Jobs, id: &str, r: Result<PathBuf, String>) -> Result<String, String> {
    jobs.finish(id);
    match r {
        Ok(p) => {
            let p = p.display().to_string();
            emit(app, Ev { id, stage: "done", percent: Some(100.0), message: Some(p.clone()), ..Default::default() });
            Ok(p)
        }
        Err(e) => {
            let stage = if e == "Cancelled" { "cancelled" } else { "error" };
            emit(app, Ev { id, stage, message: Some(e.clone()), ..Default::default() });
            Err(e)
        }
    }
}

async fn download(app: &AppHandle, jobs: &Jobs, id: &str, job: &Job) -> Result<PathBuf, String> {
    emit(app, Ev { id, stage: "downloading", percent: Some(0.0), ..Default::default() });
    let args = build_download_args(job, deps::which("aria2c"));
    let mut final_path: Option<String> = None;
    proc::run(jobs, id, "yt-dlp", &args, |line| {
        if let Some(p) = progress::parse_progress(line) {
            emit(app, Ev { id, stage: "downloading", percent: p.percent, speed: p.speed, eta: p.eta, message: None });
        } else if !line.starts_with('[') && !line.starts_with(PROGRESS_PREFIX) && Path::new(line.trim()).is_file() {
            final_path = Some(line.trim().to_string());
        }
    })
    .await
    .map_err(|e| {
        if e.contains("ERROR") { format!("{e}\n\nTip: try \"Update yt-dlp\" — YouTube changes often.") } else { e }
    })?;
    let path = PathBuf::from(final_path.ok_or("Download finished but the output file was not found")?);

    if job.mode == Mode::Audio {
        return Ok(path);
    }
    let probe = probe(&path).await?;
    let target = path.with_extension("mp4");
    let tmp = path.with_extension("clipdeck-tmp.mp4");
    transcode(app, jobs, id, &path, &tmp, &probe, false).await?;
    let _ = std::fs::remove_file(&path);
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

async fn convert(app: &AppHandle, jobs: &Jobs, id: &str, input: &Path, out_dir: Option<&Path>) -> Result<PathBuf, String> {
    if !input.is_file() {
        return Err(format!("File not found: {}", input.display()));
    }
    emit(app, Ev { id, stage: "converting", percent: Some(0.0), ..Default::default() });
    let probe = probe(input).await?;
    if probe.vcodec.is_none() && probe.acodec.is_none() {
        return Err("No audio or video found in this file".into());
    }
    let out = media::converted_path(input, out_dir, probe.vcodec.is_none());
    // Files people bring here are usually already "broken" somewhere, so always fully re-encode.
    transcode(app, jobs, id, input, &out, &probe, true).await?;
    Ok(out)
}

async fn probe(path: &Path) -> Result<Probe, String> {
    let p = path.display().to_string();
    let out = proc::output("ffprobe", &[
        "-v", "error",
        "-show_entries", "stream=codec_type,codec_name,pix_fmt,height:stream_disposition=attached_pic:format=duration",
        "-of", "json", &p,
    ]).await?;
    let json = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    Ok(media::parse_probe(&json))
}

async fn encoders() -> &'static [&'static str] {
    static CACHE: OnceLock<Vec<&'static str>> = OnceLock::new();
    if let Some(c) = CACHE.get() {
        return c;
    }
    let out = proc::output("ffmpeg", &["-hide_banner", "-encoders"]).await.unwrap_or_default();
    CACHE.get_or_init(|| media::encoder_candidates(&out))
}

/// Writes `output` in the strict presentation profile (or AAC M4A for audio-only), trying hardware encoders first.
async fn transcode(app: &AppHandle, jobs: &Jobs, id: &str, input: &Path, output: &Path, probe: &Probe, force_encode: bool) -> Result<(), String> {
    let (i, o) = (input.display().to_string(), output.display().to_string());
    let plans: Vec<VideoOut> = if probe.vcodec.is_none() {
        vec![VideoOut::None]
    } else if !force_encode && media::video_compatible(probe) {
        vec![VideoOut::Copy]
    } else {
        encoders().await.iter().map(|e| VideoOut::Encode(e)).collect()
    };
    let duration = probe.duration.filter(|d| *d > 0.0);
    let mut last_err = String::new();
    for plan in plans {
        let label = match &plan {
            VideoOut::Encode(e) => format!("Encoding with {e}"),
            VideoOut::Copy => "Optimising for presentations".into(),
            VideoOut::None => "Converting audio".into(),
        };
        let args = media::ffmpeg_args(&i, &o, plan, probe.height);
        let result = proc::run(jobs, id, "ffmpeg", &args, |line| {
            if let (Some(t), Some(d)) = (media::parse_ffmpeg_time(line), duration) {
                emit(app, Ev { id, stage: "converting", percent: Some((t / d * 100.0).clamp(0.0, 100.0)), message: Some(label.clone()), ..Default::default() });
            }
        }).await;
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(output);
                if jobs.is_cancelled(id) {
                    return Err(e);
                }
                last_err = e;
            }
        }
    }
    Err(last_err)
}
