use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
pub struct Probe {
    pub vcodec: Option<String>,
    pub pix_fmt: Option<String>,
    pub height: Option<u32>,
    pub acodec: Option<String>,
    pub duration: Option<f64>,
}

#[derive(Debug, PartialEq)]
pub enum VideoOut<'a> {
    None,
    Copy,
    Encode(&'a str),
}

pub const ENCODER_PREFERENCE: [&str; 4] =
    ["h264_nvenc", "h264_qsv", "h264_videotoolbox", "h264_amf"];

/// Parses `ffprobe -show_entries stream=codec_type,codec_name,pix_fmt:format=duration -of json`.
pub fn parse_probe(json: &Value) -> Probe {
    let mut p = Probe::default();
    for st in json["streams"].as_array().into_iter().flatten() {
        let name = st["codec_name"].as_str().map(str::to_string);
        match st["codec_type"].as_str() {
            Some("video") if p.vcodec.is_none() && st["disposition"]["attached_pic"] != 1 => {
                p.vcodec = name;
                p.pix_fmt = st["pix_fmt"].as_str().map(str::to_string);
                p.height = st["height"].as_u64().map(|h| h as u32);
            }
            Some("audio") if p.acodec.is_none() => p.acodec = name,
            _ => {}
        }
    }
    p.duration = json["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse().ok());
    p
}

/// H.264 8-bit 4:2:0 can be stream-copied; everything else must be re-encoded.
pub fn video_compatible(p: &Probe) -> bool {
    p.vcodec.as_deref() == Some("h264")
        && matches!(p.pix_fmt.as_deref(), Some("yuv420p") | Some("yuvj420p") | None)
}

pub fn encoder_candidates(ffmpeg_encoders_output: &str) -> Vec<&'static str> {
    let present: Vec<&str> = ffmpeg_encoders_output
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .collect();
    let mut v: Vec<&'static str> = ENCODER_PREFERENCE
        .iter()
        .copied()
        .filter(|e| present.contains(e))
        .collect();
    v.push("libx264");
    v
}

fn encoder_args(enc: &str) -> Vec<&'static str> {
    match enc {
        "h264_nvenc" => vec!["-preset", "p5", "-rc", "vbr", "-cq", "23", "-b:v", "0", "-pix_fmt", "yuv420p"],
        "h264_qsv" => vec!["-global_quality", "25", "-look_ahead", "0", "-pix_fmt", "nv12"],
        "h264_videotoolbox" => vec!["-b:v", "10M", "-pix_fmt", "yuv420p"],
        "h264_amf" => vec!["-rc", "cqp", "-qp_i", "20", "-qp_p", "20", "-pix_fmt", "yuv420p"],
        _ => vec!["-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"],
    }
}

pub fn ffmpeg_args(input: &str, output: &str, video: VideoOut, height: Option<u32>) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-y", "-nostats", "-progress", "pipe:1", "-i", input]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));
    match video {
        VideoOut::None => push(&["-vn", "-map", "0:a:0"]),
        VideoOut::Copy => push(&["-map", "0:v:0", "-map", "0:a:0?", "-c:v", "copy", "-tag:v", "avc1"]),
        VideoOut::Encode(enc) => {
            let level = if height.unwrap_or(0) > 1080 { "5.1" } else { "4.1" };
            push(&["-map", "0:v:0", "-map", "0:a:0?", "-c:v", enc]);
            push(&encoder_args(enc));
            push(&["-profile:v", "high", "-level:v", level, "-tag:v", "avc1"]);
            // Constant frame rate + a keyframe every 2s keeps scrubbing smooth in slide apps.
            push(&["-fps_mode", "cfr", "-force_key_frames", "expr:gte(t,n_forced*2)"]);
            push(&["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2,setsar=1"]);
        }
    }
    // Strict presentation profile: 48 kHz stereo AAC, mp42 brand, no chapters/subs/data, zeroed timestamps.
    push(&["-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2"]);
    push(&["-sn", "-dn", "-map_chapters", "-1", "-avoid_negative_ts", "make_zero"]);
    push(&["-brand", "mp42", "-movflags", "+faststart", output]);
    a
}

/// Seconds encoded so far, from `ffmpeg -progress` key=value output.
pub fn parse_ffmpeg_time(line: &str) -> Option<f64> {
    let v = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms="))?;
    v.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0)
}

/// `<dir>/<stem> (converted).<ext>`, adding a counter if that already exists.
pub fn converted_path(input: &Path, out_dir: Option<&Path>, audio_only: bool) -> PathBuf {
    let dir = out_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| input.parent().unwrap_or(Path::new(".")).to_path_buf());
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let ext = if audio_only { "m4a" } else { "mp4" };
    let mut candidate = dir.join(format!("{stem} (converted).{ext}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} (converted {n}).{ext}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn probe(v: Option<&str>, px: Option<&str>) -> Probe {
        Probe { vcodec: v.map(Into::into), pix_fmt: px.map(Into::into), ..Default::default() }
    }

    #[test]
    fn copy_only_8bit_h264() {
        assert!(video_compatible(&probe(Some("h264"), Some("yuv420p"))));
        assert!(!video_compatible(&probe(Some("vp9"), Some("yuv420p"))));
        assert!(!video_compatible(&probe(Some("h264"), Some("yuv420p10le"))));
        assert!(!video_compatible(&probe(Some("hevc"), Some("yuv420p"))));
    }

    #[test]
    fn probe_parsing_skips_cover_art() {
        let j = json!({
            "streams": [
                {"codec_type":"audio","codec_name":"opus"},
                {"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}},
                {"codec_type":"video","codec_name":"vp9","pix_fmt":"yuv420p","height":1080,"disposition":{"attached_pic":0}}
            ],
            "format": {"duration":"12.5"}
        });
        assert_eq!(parse_probe(&j), Probe {
            vcodec: Some("vp9".into()),
            pix_fmt: Some("yuv420p".into()),
            height: Some(1080),
            acodec: Some("opus".into()),
            duration: Some(12.5),
        });
    }

    #[test]
    fn encoder_candidates_filters_and_falls_back() {
        let out = " V....D h264_nvenc           NVIDIA NVENC\n V....D libx264              x264\n";
        assert_eq!(encoder_candidates(out), vec!["h264_nvenc", "libx264"]);
        assert_eq!(encoder_candidates(""), vec!["libx264"]);
    }

    #[test]
    fn x264_args_use_strict_profile() {
        let a = ffmpeg_args("in.webm", "out.mp4", VideoOut::Encode("libx264"), Some(720)).join(" ");
        for f in [
            "-c:v libx264", "-preset veryfast -crf 20", "-pix_fmt yuv420p",
            "-profile:v high -level:v 4.1", "-fps_mode cfr",
            "-c:a aac -b:a 192k -ar 48000 -ac 2", "-map_chapters -1", "-avoid_negative_ts make_zero",
            "-brand mp42 -movflags +faststart out.mp4",
        ] {
            assert!(a.contains(f), "{f} in {a}");
        }
    }

    #[test]
    fn uhd_uses_level_51() {
        let a = ffmpeg_args("i", "o.mp4", VideoOut::Encode("libx264"), Some(2160)).join(" ");
        assert!(a.contains("-level:v 5.1"));
    }

    #[test]
    fn nvenc_args_use_cq_not_crf() {
        let a = ffmpeg_args("i", "o.mp4", VideoOut::Encode("h264_nvenc"), Some(1080)).join(" ");
        assert!(!a.contains("-crf"));
        assert!(a.contains("-cq 23"));
    }

    #[test]
    fn copy_and_audio_only_args() {
        let a = ffmpeg_args("i.mkv", "o.mp4", VideoOut::Copy, None).join(" ");
        assert!(a.contains("-c:v copy") && a.contains("-c:a aac") && a.contains("+faststart"));
        assert!(!a.contains("-fps_mode"));
        let b = ffmpeg_args("i.mp3", "o.m4a", VideoOut::None, None).join(" ");
        assert!(b.contains("-vn") && b.contains("-c:a aac"));
    }

    #[test]
    fn ffmpeg_time() {
        assert_eq!(parse_ffmpeg_time("out_time_us=2500000"), Some(2.5));
        assert_eq!(parse_ffmpeg_time("out_time_us=N/A"), None);
        assert_eq!(parse_ffmpeg_time("frame=10"), None);
    }

    #[test]
    fn converted_naming() {
        let dir = std::env::temp_dir().join("clipdeck-test-naming");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("talk.mov");
        assert_eq!(converted_path(&input, None, false), dir.join("talk (converted).mp4"));
        std::fs::write(dir.join("talk (converted).mp4"), b"").unwrap();
        assert_eq!(converted_path(&input, None, false), dir.join("talk (converted 2).mp4"));
        assert_eq!(converted_path(&input, None, true), dir.join("talk (converted).m4a"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
