//! Audio tracks of a video (YouTube dubs and other multi-language uploads).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioTrack {
    /// yt-dlp language code ("es-US"), used to pick the stream.
    pub lang: String,
    /// "Spanish (US)".
    pub label: String,
    /// The language spoken in the upload (not a dub).
    pub original: bool,
}

#[cfg_attr(not(desktop), allow(dead_code))]
#[derive(Default, Deserialize)]
#[serde(default)]
struct Probe {
    formats: Vec<Format>,
    duration: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Format {
    language: Option<String>,
    format_note: Option<String>,
    vcodec: Option<String>,
    acodec: Option<String>,
    height: Option<u32>,
    fps: Option<f64>,
    /// Total bitrate in kbit/s.
    tbr: Option<f64>,
}

/// What a video offers at most, so the app can say which choices need AI.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Info {
    pub tracks: Vec<AudioTrack>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    /// Seconds.
    pub duration: Option<f64>,
    /// Per height: the highest and lowest video bitrate offered (kbit/s).
    pub rates: Vec<(u32, f64, f64)>,
    /// The best audio bitrate (kbit/s), added to each video estimate.
    pub audio_kbps: f64,
}

impl Info {
    /// Approximate bytes for a download of at most `height` (None: the best),
    /// with the highest bitrate or the lowest (`saver`).
    pub fn estimate(&self, height: Option<u32>, saver: bool) -> Option<u64> {
        let d = self.duration?;
        let (_, hi, lo) = self
            .rates
            .iter()
            .filter(|r| height.is_none_or(|h| r.0 <= h))
            .max_by_key(|r| r.0)?;
        let kbps = if saver { *lo } else { *hi } + self.audio_kbps;
        Some((kbps * 1000.0 / 8.0 * d) as u64)
    }
}

/// "85 MB", "1,2 GB".
pub fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.0;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0).replace('.', tl!(",", "."))
    } else if mb >= 10.0 {
        format!("{} MB", mb.round())
    } else {
        format!("{:.1} MB", mb).replace('.', tl!(",", "."))
    }
}

/// The distinct audio languages of `url`; empty when there is only one.
#[cfg(desktop)]
pub async fn list(app: &tauri::AppHandle, url: &str) -> Result<Vec<AudioTrack>, String> {
    let mut args: Vec<String> = ["--no-playlist", "--skip-download"]
        .map(String::from)
        .to_vec();
    args.extend(crate::downloads::youtube_args(url));
    let probe: Probe = crate::extras::dump_json(app, args, &crate::downloads::engine_url(url)).await?;
    Ok(tracks(&probe.formats))
}

/// Audio tracks plus the tallest and smoothest video stream of `url`.
#[cfg(desktop)]
pub async fn inspect(app: &tauri::AppHandle, url: &str) -> Result<Info, String> {
    let mut args: Vec<String> = ["--no-playlist", "--skip-download"]
        .map(String::from)
        .to_vec();
    args.extend(crate::downloads::youtube_args(url));
    let probe: Probe = crate::extras::dump_json(app, args, &crate::downloads::engine_url(url)).await?;
    let mut i = info(&probe.formats);
    i.duration = probe.duration;
    Ok(i)
}

#[cfg_attr(not(desktop), allow(dead_code))]
fn info(formats: &[Format]) -> Info {
    let video = formats.iter().filter(|f| f.vcodec.as_deref() != Some("none"));
    Info {
        tracks: tracks(formats),
        height: video.clone().filter_map(|f| f.height).max(),
        fps: video.clone().filter_map(|f| f.fps).fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x)))),
        duration: None,
        rates: {
            let mut r: Vec<(u32, f64, f64)> = Vec::new();
            for f in video {
                let (Some(h), Some(t)) = (f.height, f.tbr.filter(|t| *t > 0.0)) else { continue };
                match r.iter_mut().find(|x| x.0 == h) {
                    Some(x) => {
                        x.1 = x.1.max(t);
                        x.2 = x.2.min(t);
                    }
                    None => r.push((h, t, t)),
                }
            }
            r.sort_by_key(|x| x.0);
            r
        },
        audio_kbps: formats
            .iter()
            .filter(|f| f.vcodec.as_deref() == Some("none"))
            .filter_map(|f| f.tbr)
            .fold(0.0, f64::max),
    }
}

#[cfg_attr(not(desktop), allow(dead_code))]
fn tracks(formats: &[Format]) -> Vec<AudioTrack> {
    let mut out: Vec<AudioTrack> = Vec::new();
    for f in formats {
        let audio_only = f.vcodec.as_deref() == Some("none")
            && f.acodec.as_deref().is_some_and(|a| a != "none");
        let Some(lang) = f.language.as_deref().filter(|l| valid_lang(l)) else {
            continue;
        };
        if !audio_only {
            continue;
        }
        let note = f.format_note.as_deref().unwrap_or("");
        let original = note.contains("original");
        let label = label(note).unwrap_or_else(|| lang.to_string());
        match out.iter_mut().find(|t| t.lang == lang) {
            Some(t) => {
                t.original |= original;
                if t.label == t.lang {
                    t.label = label;
                }
            }
            None => out.push(AudioTrack { lang: lang.into(), label, original }),
        }
    }
    if out.len() < 2 {
        return Vec::new();
    }
    // Original first, then alphabetical.
    out.sort_by(|a, b| b.original.cmp(&a.original).then(a.label.cmp(&b.label)));
    out
}

/// "Spanish (US) original (default), medium, DRC" -> "Spanish (US)".
#[cfg_attr(not(desktop), allow(dead_code))]
fn label(note: &str) -> Option<String> {
    let head = note.split(',').next()?.trim();
    let head = head
        .replace("original (default)", "")
        .replace("(default)", "")
        .replace("original", "");
    let head = head.trim();
    let generic = ["low", "medium", "high", "ultralow", ""];
    (!generic.contains(&head)).then(|| head.to_string())
}

/// Language codes go into a yt-dlp format filter, so keep them plain.
pub fn valid_lang(lang: &str) -> bool {
    !lang.is_empty() && lang.len() <= 15 && lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Prefers the audio in `lang`, falling back to the normal choice when the
/// site has no stream in that language: "bv*+ba/b" ->
/// "bv*+ba[language=es]/bv*+ba/b".
pub fn with_language(format: &str, lang: &str) -> String {
    let filter = format!("[language={lang}]");
    let preferred: Vec<String> = format
        .split('/')
        .filter_map(|part| {
            if let Some(i) = part.find("+ba") {
                let at = i + 3;
                Some(format!("{}{filter}{}", &part[..at], &part[at..]))
            } else if part.starts_with("ba") {
                Some(format!("ba{filter}{}", &part[2..]))
            } else {
                None
            }
        })
        .collect();
    if preferred.is_empty() {
        return format.to_string();
    }
    format!("{}/{format}", preferred.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(lang: &str, note: &str) -> Format {
        Format {
            language: Some(lang.into()),
            format_note: Some(note.into()),
            vcodec: Some("none".into()),
            acodec: Some("mp4a.40.2".into()),
            height: None,
            fps: None,
            tbr: None,
        }
    }

    #[test]
    fn info_reports_the_best_video_stream() {
        let v = |h: u32, fps: f64| Format {
            vcodec: Some("vp9".into()),
            height: Some(h),
            fps: Some(fps),
            ..audio("en", "")
        };
        // An audio-only stream with a bogus height must not count.
        let mut a = audio("en", "medium");
        a.height = Some(4320);
        let i = info(&[v(720, 30.0), v(1080, 60.0), a]);
        assert_eq!((i.height, i.fps), (Some(1080), Some(60.0)));
        assert_eq!(info(&[]).height, None);
    }

    #[test]
    fn estimates_size_from_bitrate_and_duration() {
        let v = |h: u32, tbr: f64| Format { vcodec: Some("vp9".into()), height: Some(h), tbr: Some(tbr), ..audio("en", "") };
        let mut a = audio("en", "medium");
        a.tbr = Some(128.0);
        let mut i = info(&[v(720, 1000.0), v(720, 2000.0), v(1080, 4000.0), a]);
        i.duration = Some(100.0);
        // (2000 + 128) kbit/s * 100 s / 8 = 26.6 MB
        assert_eq!(i.estimate(Some(720), false), Some(26_600_000));
        assert_eq!(i.estimate(Some(720), true), Some(14_100_000));
        assert_eq!(i.estimate(None, false), Some(51_600_000));
        assert_eq!(human_size(26_600_000), "27 MB");
        assert_eq!(human_size(1_260_000_000), "1,3 GB");
        assert_eq!(human_size(4_260_000), "4,3 MB");
    }

    #[test]
    fn lists_each_language_once_with_the_original_first() {
        let formats = vec![
            audio("en-US", "English (US), medium"),
            audio("es-US", "Spanish (US) original (default), low"),
            audio("es-US", "Spanish (US) original (default), medium, DRC"),
            audio("pt-BR", "Portuguese (BR), medium"),
            Format { vcodec: Some("avc1".into()), ..audio("fr", "1080p") },
        ];
        let t = tracks(&formats);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0], AudioTrack { lang: "es-US".into(), label: "Spanish (US)".into(), original: true });
        assert_eq!(t[1].label, "English (US)");
        assert!(!t[1].original);
    }

    #[test]
    fn a_single_language_shows_no_choice() {
        assert!(tracks(&[audio("es", "medium"), audio("es", "low")]).is_empty());
    }

    #[test]
    fn the_chosen_language_is_tried_before_the_usual_format() {
        assert_eq!(with_language("bv*+ba/b", "en-US"), "bv*+ba[language=en-US]/bv*+ba/b");
        assert_eq!(with_language("ba/b", "es"), "ba[language=es]/ba/b");
        assert_eq!(
            with_language("bv*[height<=720]+ba/b[height<=720]", "es"),
            "bv*[height<=720]+ba[language=es]/bv*[height<=720]+ba/b[height<=720]"
        );
        assert_eq!(with_language("ba[ext=m4a]/ba/b", "es"), "ba[language=es][ext=m4a]/ba[language=es]/ba[ext=m4a]/ba/b");
    }

    #[test]
    fn rejects_codes_that_could_break_the_filter() {
        assert!(valid_lang("es-419"));
        assert!(!valid_lang("es]/b"));
        assert!(!valid_lang(""));
    }
}
