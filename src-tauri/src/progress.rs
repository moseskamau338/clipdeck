use crate::args::PROGRESS_PREFIX;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub url: String,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Info {
    Video { entry: Entry, channel: Option<String> },
    Playlist { title: String, entries: Vec<Entry> },
}

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct Progress {
    pub percent: Option<f64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn entry(v: &Value) -> Option<Entry> {
    let id = s(v, "id")?;
    let thumbnail = s(v, "thumbnail").or_else(|| {
        v.get("thumbnails")
            .and_then(Value::as_array)
            .and_then(|t| t.last())
            .and_then(|t| s(t, "url"))
    });
    Some(Entry {
        url: s(v, "webpage_url")
            .unwrap_or_else(|| format!("https://www.youtube.com/watch?v={id}")),
        title: s(v, "title").unwrap_or_else(|| "(untitled)".into()),
        duration: v.get("duration").and_then(Value::as_f64),
        thumbnail,
        id,
    })
}

pub fn parse_info(json: &Value) -> Result<Info, String> {
    if let Some(entries) = json.get("entries").and_then(Value::as_array) {
        return Ok(Info::Playlist {
            title: s(json, "title").unwrap_or_else(|| "Playlist".into()),
            entries: entries.iter().filter_map(entry).collect(),
        });
    }
    let e = entry(json).ok_or("yt-dlp returned no video id")?;
    Ok(Info::Video {
        entry: e,
        channel: s(json, "channel").or_else(|| s(json, "uploader")),
    })
}

fn field(x: &str) -> Option<String> {
    let t = x.trim();
    if t.is_empty() || t == "NA" || t == "N/A" || t.starts_with("Unknown") {
        None
    } else {
        Some(t.to_string())
    }
}

pub fn parse_progress(line: &str) -> Option<Progress> {
    if let Some(i) = line.find(PROGRESS_PREFIX) {
        let rest = line[i + PROGRESS_PREFIX.len()..].strip_prefix('|')?;
        let mut p = rest.split('|');
        let percent = p
            .next()
            .and_then(field)
            .and_then(|x| x.trim_end_matches('%').trim().parse().ok());
        return Some(Progress {
            percent,
            speed: p.next().and_then(field),
            eta: p.next().and_then(field),
        });
    }
    parse_aria2(line)
}

/// `[#61dea6 45MiB/162MiB(27%) CN:16 DL:1.0MiB ETA:1m54s]`
fn parse_aria2(line: &str) -> Option<Progress> {
    let body = line.trim().strip_prefix("[#")?.split(']').next()?;
    let percent = body
        .split_once('(')
        .and_then(|(_, r)| r.split_once("%)"))
        .and_then(|(n, _)| n.parse().ok());
    let token = |k: &str| {
        body.split_whitespace()
            .find_map(|t| t.strip_prefix(k))
            .map(str::to_string)
    };
    Some(Progress {
        percent,
        speed: token("DL:").map(|s| format!("{s}/s")),
        eta: token("ETA:"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn progress_full() {
        let p = parse_progress("CDPROG|  42.5%|3.20MiB/s|00:12").unwrap();
        assert_eq!(p.percent, Some(42.5));
        assert_eq!(p.speed.as_deref(), Some("3.20MiB/s"));
        assert_eq!(p.eta.as_deref(), Some("00:12"));
    }

    #[test]
    fn progress_unknown_values() {
        for l in ["CDPROG|N/A|N/A|N/A", "CDPROG|NA|NA|NA", "CDPROG|  0.0%|Unknown B/s|Unknown"] {
            let p = parse_progress(l).unwrap();
            assert_eq!(p.speed, None, "{l}");
            assert_eq!(p.eta, None, "{l}");
        }
    }

    #[test]
    fn progress_ignores_other_lines() {
        assert_eq!(parse_progress("[youtube] foo: Downloading webpage"), None);
        assert_eq!(parse_progress(""), None);
    }

    #[test]
    fn progress_from_aria2() {
        let p = parse_progress("[#61dea6 45MiB/162MiB(27%) CN:16 DL:1.0MiB ETA:1m54s]").unwrap();
        assert_eq!(p.percent, Some(27.0));
        assert_eq!(p.speed.as_deref(), Some("1.0MiB/s"));
        assert_eq!(p.eta.as_deref(), Some("1m54s"));
        let q = parse_progress("[#397542 512KiB/614KiB(83%) CN:1 DL:128KiB]").unwrap();
        assert_eq!(q.eta, None);
    }

    #[test]
    fn progress_template_after_aria2_output() {
        let p = parse_progress("[#397542 512KiB/614KiB(83%) CN:1 DL:128KiB]CDPROG|100.0%|95.65KiB/s|NA").unwrap();
        assert_eq!(p.percent, Some(100.0));
    }

    #[test]
    fn info_playlist() {
        let j = json!({"_type":"playlist","title":"P","entries":[{"id":"a","title":"A"},{"id":"b"}]});
        match parse_info(&j).unwrap() {
            Info::Playlist { title, entries } => {
                assert_eq!(title, "P");
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[0].url, "https://www.youtube.com/watch?v=a");
                assert_eq!(entries[1].title, "(untitled)");
            }
            _ => panic!("expected playlist"),
        }
    }

    #[test]
    fn info_video() {
        let j = json!({"id":"x","title":"X","duration":12.0,"thumbnail":"t","channel":"C","webpage_url":"u"});
        match parse_info(&j).unwrap() {
            Info::Video { entry, channel } => {
                assert_eq!(entry.title, "X");
                assert_eq!(entry.url, "u");
                assert_eq!(entry.duration, Some(12.0));
                assert_eq!(channel.as_deref(), Some("C"));
            }
            _ => panic!("expected video"),
        }
    }

    #[test]
    fn info_tolerates_missing_fields() {
        let j = json!({"entries":[{"id":"a","title":null,"duration":null}, {"title":"no id"}]});
        match parse_info(&j).unwrap() {
            Info::Playlist { entries, .. } => assert_eq!(entries.len(), 1),
            _ => panic!(),
        }
    }
}
