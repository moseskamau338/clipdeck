use serde::Deserialize;

pub const PROGRESS_PREFIX: &str = "CDPROG";

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Video,
    Audio,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Job {
    pub url: String,
    pub mode: Mode,
    pub height: Option<u32>,
    pub audio_format: String,
    pub out_dir: String,
}

/// Prefer H.264 + AAC (plays everywhere), then fall back to anything at that height.
pub fn video_format(height: Option<u32>) -> String {
    let h = height.map(|h| format!("[height<={h}]")).unwrap_or_default();
    format!("bv*[vcodec^=avc1]{h}+ba[ext=m4a]/b[vcodec^=avc1]{h}/bv*{h}+ba/b{h}")
}

pub fn build_download_args(job: &Job, has_aria2: bool) -> Vec<String> {
    let mut a: Vec<String> = [
        "--no-playlist",
        "--newline",
        "--progress",
        "--no-colors",
        "--windows-filenames",
        "-N",
        "8",
        "-o",
        "%(title).150B [%(id)s].%(ext)s",
        "--progress-template",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push(format!(
        "download:{PROGRESS_PREFIX}|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s"
    ));
    a.extend(["-P".into(), job.out_dir.clone()]);
    a.extend(["--print".into(), "after_move:filepath".into()]);

    match job.mode {
        Mode::Video => {
            a.extend(["-f".into(), video_format(job.height)]);
            a.extend(["--merge-output-format".into(), "mp4".into()]);
            a.extend([
                "--postprocessor-args".into(),
                "Merger+ffmpeg:-movflags +faststart".into(),
            ]);
        }
        Mode::Audio => {
            let fmt = if job.audio_format == "mp3" { "mp3" } else { "m4a" };
            a.extend(["-f".into(), "ba[ext=m4a]/ba".into(), "-x".into()]);
            a.extend(["--audio-format".into(), fmt.into()]);
            a.extend(["--audio-quality".into(), "0".into()]);
        }
    }

    if has_aria2 {
        a.extend(["--downloader".into(), "aria2c".into()]);
        a.extend(["--downloader-args".into(), "aria2c:-x16 -s16 -k1M".into()]);
    }

    a.push("--".into());
    a.push(job.url.clone());
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(mode: Mode, height: Option<u32>, af: &str) -> Job {
        Job {
            url: "https://youtu.be/x".into(),
            mode,
            height,
            audio_format: af.into(),
            out_dir: "C:\\out".into(),
        }
    }

    fn has_pair(a: &[String], k: &str, v: &str) -> bool {
        a.windows(2).any(|w| w[0] == k && w[1] == v)
    }

    #[test]
    fn video_format_with_height() {
        assert_eq!(
            video_format(Some(1080)),
            "bv*[vcodec^=avc1][height<=1080]+ba[ext=m4a]/b[vcodec^=avc1][height<=1080]/bv*[height<=1080]+ba/b[height<=1080]"
        );
    }

    #[test]
    fn video_format_best_has_no_height() {
        assert!(!video_format(None).contains("height"));
    }

    #[test]
    fn video_args() {
        let a = build_download_args(&job(Mode::Video, Some(720), "m4a"), false);
        assert!(has_pair(&a, "--merge-output-format", "mp4"));
        assert!(has_pair(&a, "-N", "8"));
        assert!(has_pair(&a, "-P", "C:\\out"));
        assert!(has_pair(&a, "--print", "after_move:filepath"));
        assert!(has_pair(&a, "--postprocessor-args", "Merger+ffmpeg:-movflags +faststart"));
        // --print implies --quiet, so --progress is required for progress events.
        for f in ["--no-playlist", "--newline", "--progress", "--windows-filenames"] {
            assert!(a.contains(&f.to_string()), "{f}");
        }
        assert_eq!(a.last().unwrap(), "https://youtu.be/x");
        assert!(!a.contains(&"--downloader".to_string()));
    }

    #[test]
    fn audio_mp3_args() {
        let a = build_download_args(&job(Mode::Audio, None, "mp3"), false);
        assert!(a.contains(&"-x".to_string()));
        assert!(has_pair(&a, "--audio-format", "mp3"));
        assert!(has_pair(&a, "--audio-quality", "0"));
        assert!(!a.contains(&"--merge-output-format".to_string()));
    }

    #[test]
    fn aria2_args() {
        let a = build_download_args(&job(Mode::Video, None, "m4a"), true);
        assert!(has_pair(&a, "--downloader", "aria2c"));
        assert!(has_pair(&a, "--downloader-args", "aria2c:-x16 -s16 -k1M"));
    }
}
