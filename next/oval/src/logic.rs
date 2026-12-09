//! Pure UI logic ported from ui/app.js: link parsing, which tab a link belongs
//! to, and the Spanish number/time formats the UI shows. No UI types here, so
//! everything is unit-tested.

use std::sync::OnceLock;

use regex::Regex;
use url::Url;

/// `normalizeUrl` in app.js: trims wrappers, decodes an encoded link, adds
/// https:// to bare domains. `None` when it is not a web link.
pub fn normalize_url(raw: &str) -> Option<String> {
    let mut s = raw
        .trim()
        .trim_start_matches(['<', '"', '\'', '(', '[', '{'])
        .trim_end_matches(['>', '"', '\'', ']', '}', ',', '.', ';'])
        .to_string();
    while s.ends_with(')') && s.matches(')').count() > s.matches('(').count() {
        s.pop();
    }
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http%3a%2f%2f") || lower.starts_with("https%3a%2f%2f") {
        s = percent_decode(&s)?;
    }
    if s.starts_with("//") {
        s = format!("https:{s}");
    }
    let lower = s.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        static BARE: OnceLock<Regex> = OnceLock::new();
        let bare = BARE.get_or_init(|| Regex::new(r"^[\w-]+(\.[\w-]+)+(/|$)").unwrap());
        if !bare.is_match(&s) {
            return None;
        }
        s = format!("https://{s}");
    }
    let u = Url::parse(&s).ok()?;
    u.host_str().filter(|h| !h.is_empty())?;
    Some(u.to_string())
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `extractUrls`: shared captions and Markdown often wrap the link in text.
pub fn extract_urls(text: &str) -> Vec<String> {
    static EXPLICIT: OnceLock<Regex> = OnceLock::new();
    let re = EXPLICIT.get_or_init(|| {
        Regex::new(r#"(?i)https?://(?:\[[0-9a-f:.%]+\]|[^\s<>"\[\]])[^\s<>"\[\]]*"#).unwrap()
    });
    let mut out: Vec<String> = Vec::new();
    let candidates = re
        .find_iter(text)
        .map(|m| m.as_str())
        .chain(text.split_whitespace().filter(|p| !p.contains("://")));
    for c in candidates {
        if let Some(u) = normalize_url(c) {
            if !out.contains(&u) {
                out.push(u);
            }
        }
    }
    out
}

/// Hostname without "www." or "m.".
pub fn host_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .map(|h| h.strip_prefix("www.").or(h.strip_prefix("m.")).unwrap_or(&h).to_string())
        .unwrap_or_default()
}

pub fn is_youtube(url: &str) -> bool {
    let h = host_of(url);
    h == "youtube.com" || h.ends_with(".youtube.com") || h == "youtu.be"
}

/// Instagram paths that are never a profile name.
const IG_RESERVED: &[&str] = &[
    "p", "reel", "reels", "tv", "stories", "explore", "accounts", "direct", "about", "developer",
    "legal", "web", "challenge", "api", "emails", "privacy", "terms",
];

/// "usuario" for instagram.com/usuario/, /usuario/reels/, /usuario/tagged/.
pub fn instagram_profile(url: &str) -> Option<(String, String)> {
    if host_of(url) != "instagram.com" {
        return None;
    }
    let u = Url::parse(url).ok()?;
    let parts: Vec<&str> = u.path_segments()?.filter(|p| !p.is_empty()).collect();
    let user = *parts.first()?;
    if IG_RESERVED.contains(&user.to_ascii_lowercase().as_str())
        || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
    {
        return None;
    }
    let section = match parts.get(1).copied() {
        None => "posts",
        Some("reels") => "reels",
        Some("tagged") => "tagged",
        _ => return None,
    };
    (parts.len() <= 2).then(|| (user.to_string(), section.to_string()))
}

/// `isCollection`: whole channels, profiles and playlists go to "Canal".
/// A live platform's name, brand color (RGB) and 24x24 outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Platform {
    pub name: &'static str,
    pub rgb: u32,
    pub icon: &'static str,
}

pub fn platform(url: &str) -> Option<Platform> {
    let url = normalize_url(url.split_whitespace().next()?)?;
    let host = host_of(&url);
    let is = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    let p = |name, rgb, icon| Some(Platform { name, rgb, icon });
    if is("twitch.tv") {
        p("Twitch", 0x9146ff, "M5 3h15v10l-4 4h-4l-3 3v-3H5z M11 8v4M16 8v4")
    } else if is("kick.com") {
        p("Kick", 0x53fc18, "M5 4h5v4l3-4h6l-6 8 6 8h-6l-3-4v4H5z")
    } else if is("youtube.com") || is("youtu.be") {
        p("YouTube", 0xff4040, "M3 8a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3z M10 9l5 3-5 3z")
    } else if is("tiktok.com") {
        p("TikTok", 0x25f4ee, "M14 4v11a4 4 0 1 1-4-4 M14 4c.5 3 2.5 4.500 5 5")
    } else if is("x.com") || is("twitter.com") {
        p("X", 0xe7e9ea, "M5 4l14 16M19 4L5 20")
    } else if is("facebook.com") || is("fb.watch") {
        p("Facebook", 0x3b8bff, "M14 21v-8h3l.500-3H14V8c0-1 .500-2 2-2h1.500V3.200C17 3 16 3 15 3c-2.500 0-4 1.500-4 4v3H8v3h3v8")
    } else if is("instagram.com") {
        p("Instagram", 0xe1306c, "M8 3h8a5 5 0 0 1 5 5v8a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5V8a5 5 0 0 1 5-5z M12 8.500a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7z")
    } else if is("bilibili.com") || is("b23.tv") {
        p("Bilibili", 0xfb7299, "M5 7h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2z M8 3l3 4M16 3l-3 4 M8 12v2M16 12v2")
    } else {
        const PLAY: &str = "M5 5h14v14H5z M10 9l5 3-5 3z";
        const OTHERS: &[(&str, &str, u32)] = &[
            ("vimeo.com", "Vimeo", 0x1ab7ea),
            ("dailymotion.com", "Dailymotion", 0x00aaff),
            ("rumble.com", "Rumble", 0x85c742),
            ("odysee.com", "Odysee", 0xef4056),
            ("rutube.ru", "Rutube", 0x14b8c8),
            ("vk.com", "VK", 0x3f8ae0),
            ("vkvideo.ru", "VK", 0x3f8ae0),
            ("nicovideo.jp", "Niconico", 0xb8b8c0),
            ("acfun.cn", "AcFun", 0xfd4c5d),
            ("youku.com", "Youku", 0x1ebeff),
            ("douyu.com", "Douyu", 0xff7a00),
            ("huya.com", "Huya", 0xffa800),
            ("douyin.com", "Douyin", 0xfe2c55),
            ("chzzk.naver.com", "CHZZK", 0x00ffa3),
            ("sooplive.co.kr", "SOOP", 0x3d9cff),
            ("picarto.tv", "Picarto", 0x35c07a),
            ("bigo.tv", "Bigo", 0x00d0c0),
            ("trovo.live", "Trovo", 0x19d66b),
        ];
        let found = OTHERS.iter().find(|o| is(o.0));
        // PeerTube has no single domain: its addresses give it away.
        let peertube = ["/videos/watch/", "/c/", "/a/", "/w/"]
            .iter()
            .any(|m| url.contains(m))
            && (host.contains("tube") || url.contains("/videos"));
        match found {
            Some(&(_, name, rgb)) => p(name, rgb, PLAY),
            None if peertube => p("PeerTube", 0xf1680d, PLAY),
            None => None,
        }
    }
}

pub fn is_collection(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    let host = host_of(url);
    let path = u.path();
    if host == "youtube.com" || host == "music.youtube.com" {
        let q: Vec<String> = u.query_pairs().map(|(k, _)| k.into_owned()).collect();
        if q.iter().any(|k| k == "list") && !q.iter().any(|k| k == "v") {
            return true;
        }
        static YT: OnceLock<Regex> = OnceLock::new();
        static NOT: OnceLock<Regex> = OnceLock::new();
        let yt = YT.get_or_init(|| Regex::new(r"^/(@[^/]+|channel/|c/|user/)").unwrap());
        let not = NOT.get_or_init(|| Regex::new(r"/(live|watch)\b").unwrap());
        return yt.is_match(path) && !not.is_match(path);
    }
    if host == "tiktok.com" {
        static TT: OnceLock<Regex> = OnceLock::new();
        return TT.get_or_init(|| Regex::new(r"^/@[^/]+/?$").unwrap()).is_match(path);
    }
    if host == "kick.com" || host == "twitch.tv" {
        static KT: OnceLock<Regex> = OnceLock::new();
        let has_clip = u.query_pairs().any(|(k, _)| k == "clip");
        return KT
            .get_or_init(|| Regex::new(r"^/[\w-]+/(videos|clips|profile)/?$").unwrap())
            .is_match(path)
            && !has_clip;
    }
    let page = |p: &str| Regex::new(p).unwrap().is_match(path);
    match host.as_str() {
        "vimeo.com" => page(r"^/(channels|showcase)/[^/]+/?$"),
        "dailymotion.com" => page(r"^/playlist/[^/]+/?$"),
        "rumble.com" => page(r"^/(c|user)/[^/]+(/videos)?/?$"),
        "odysee.com" => page(r"^/@[^/]+/?$"),
        "rutube.ru" => page(r"^/channel/\d+"),
        "nicovideo.jp" => page(r"^/user/\d+(/video)?/?$"),
        "space.bilibili.com" => page(r"^/\d+"),
        _ => {
            // PeerTube instances: /c/channel and /a/account
            page(r"^/[ca]/[^/]+/videos/?$")
                || instagram_profile(url).is_some()
                || crate::social::profile(url).is_some()
        }
    }
}

/// `isLive`: live channels go to "Directo".
pub fn is_live(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    let host = host_of(url);
    let path = u.path().trim_end_matches('/');
    let re = |p: &str| Regex::new(p).unwrap().is_match(path);
    match host.as_str() {
        "twitch.tv" => re(r"^/\w+$") && !re(r"^/(videos|directory|downloads|settings)$"),
        "kick.com" => {
            re(r"^/[\w-]+$")
                && !u.query_pairs().any(|(k, _)| k == "clip")
                && !re(r"^/(categories|search|auth|videos|clips)$")
        }
        "youtube.com" => re(r"/live(/|$)"),
        "tiktok.com" => re(r"^/@[^/]+/live$"),
        "instagram.com" => re(r"/live$"),
        "live.bilibili.com" => re(r"^/\d+$"),
        "douyu.com" | "huya.com" => re(r"^/\w+$"),
        "live.nicovideo.jp" => re(r"^/watch/lv\d+$"),
        "chzzk.naver.com" => re(r"^/live/\w+$"),
        "play.sooplive.co.kr" => re(r"^/\w+(/\d+)?$"),
        "picarto.tv" | "trovo.live" => re(r"^/(s/)?\w+$"),
        "bigo.tv" => re(r"^/\w+$"),
        _ => false,
    }
}

/// Collection sections offered for a channel link, as (key, label).
pub fn channel_sections(url: Option<&str>) -> Vec<(&'static str, &'static str)> {
    let host = url.map(host_of).unwrap_or_default();
    if host == "kick.com" || host == "twitch.tv" {
        vec![("videos", tl!("Vídeos", "Videos")), ("clips", "Clips")]
    } else if host == "instagram.com" {
        vec![("posts", tl!("Publicaciones", "Posts")), ("reels", "Reels"), ("tagged", tl!("Etiquetadas", "Tagged"))]
    } else {
        vec![("videos", tl!("Vídeos", "Videos")), ("shorts", "Shorts"), ("streams", tl!("Directos", "Streams"))]
    }
}

/// Sites without collection sections hide the section switch.
pub fn channel_has_sections(url: Option<&str>) -> bool {
    match url {
        None => true,
        Some(u) => {
            let h = host_of(u);
            is_youtube(u) || h == "kick.com" || h == "twitch.tv" || h == "instagram.com"
        }
    }
}

/// Rewrites a channel link to point at `section` (app.js does the same so the
/// link's own section doesn't override the click).
pub fn with_section(url: &str, section: &str) -> String {
    let Ok(mut u) = Url::parse(url) else { return url.to_string() };
    let host = host_of(url);
    if let Some((user, _)) = instagram_profile(url) {
        let tail = if section == "posts" { String::new() } else { format!("{section}/") };
        return format!("https://www.instagram.com/{user}/{tail}");
    }
    if !(is_youtube(url) || host == "kick.com" || host == "twitch.tv") {
        return url.to_string();
    }
    static TAIL: OnceLock<Regex> = OnceLock::new();
    let tail = TAIL.get_or_init(|| Regex::new(r"/(videos|shorts|streams|clips|profile)/?$").unwrap());
    let base = tail.replace(u.path(), "").trim_end_matches('/').to_string();
    u.set_path(&format!("{base}/{section}"));
    let keep: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k != "filter" && k != "range")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if keep.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(keep);
    }
    u.to_string()
}

/// The section named by a pasted link (".../shorts", "?filter=clips").
pub fn section_from_url(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    if u.query_pairs().any(|(k, v)| k == "filter" && v == "clips") {
        return Some("clips".into());
    }
    if let Some((_, s)) = instagram_profile(url) {
        return Some(s);
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"/(videos|shorts|streams|clips)/?$").unwrap())
        .captures(u.path())
        .map(|c| c[1].to_string())
}

// ---------- Formatting (Spanish locale, like Intl "es") ----------

fn es1(n: f64) -> String {
    format!("{n:.1}").replace('.', tl!(",", "."))
}

/// `bytes`: "512 KB", "1,5 MB".
pub fn bytes(n: f64) -> String {
    if !(n > 0.0) {
        return String::new();
    }
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut n, mut i) = (n, 0);
    while n >= 1024.0 && i < U.len() - 1 {
        n /= 1024.0;
        i += 1;
    }
    if i >= 2 {
        format!("{} {}", es1(n), U[i])
    } else {
        format!("{} {}", n.round(), U[i])
    }
}

/// `clock`: "45 s", "3:07", "1:02:03".
pub fn clock(sec: Option<f64>) -> String {
    let Some(sec) = sec.filter(|s| s.is_finite() && *s >= 0.0) else { return String::new() };
    let sec = sec.round() as u64;
    if sec < 60 {
        return format!("{sec} s");
    }
    stamp(sec as f64)
}

/// `stamp`: always "m:ss" or "h:mm:ss".
pub fn stamp(sec: f64) -> String {
    let sec = sec.max(0.0).round() as u64;
    let (h, m, s) = (sec / 3600, sec % 3600 / 60, sec % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `mbps`: live bitrate in megabits.
pub fn mbps(bytes_per_sec: f64) -> String {
    format!("{} Mb/s", es1(bytes_per_sec * 8.0 / 1e6))
}

/// Lowercase without accents, so "camion" finds "Camión".
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// Letters and digits only, for matching titles against file names.
pub fn title_key(s: &str) -> String {
    fold(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Same cases as tests/test_urls.cjs.
    #[test]
    fn extract_matches_app_js() {
        let tiktok = "https://www.tiktok.com/@greekk_16/video/7134386723718466822?lang=es";
        for text in [
            tiktok.to_string(),
            format!("Mira este video {tiktok}"),
            format!("[TikTok]({tiktok})"),
            format!("<{tiktok}>"),
            format!("({tiktok})."),
            format!("{tiktok}\n{tiktok}"),
        ] {
            assert_eq!(extract_urls(&text), vec![tiktok.to_string()], "{text}");
        }
        assert_eq!(
            extract_urls("x.com/webmobtech/status/1401028705259081728/video/1"),
            vec!["https://x.com/webmobtech/status/1401028705259081728/video/1"]
        );
        let encoded = "https%3A%2F%2Fwww.tiktok.com%2F%40greekk_16%2Fvideo%2F7134386723718466822%3Flang%3Des";
        assert_eq!(extract_urls(encoded), vec![tiktok.to_string()]);
        assert_eq!(extract_urls("//example.com/video.mp4"), vec!["https://example.com/video.mp4"]);
        assert_eq!(extract_urls("https://[::1]/video.mp4"), vec!["https://[::1]/video.mp4"]);
        let signed = "https://example.com/video%20name.mp4?signature=a%2Bb%3D&expires=123";
        assert_eq!(extract_urls(signed), vec![signed.to_string()]);
        assert_eq!(
            extract_urls(&format!("{tiktok} example.com/a.mp4")),
            vec![tiktok.to_string(), "https://example.com/a.mp4".to_string()]
        );
        assert!(extract_urls("texto sin enlaces").is_empty());
        assert!(extract_urls("javascript:alert(1)").is_empty());
    }

    #[test]
    fn tabs_for_links() {
        assert!(is_collection("https://www.youtube.com/@mkbhd"));
        assert!(is_collection("https://www.youtube.com/playlist?list=PL1"));
        assert!(!is_collection("https://www.youtube.com/watch?v=x&list=PL1"));
        assert!(is_collection("https://www.tiktok.com/@user"));
        assert!(is_collection("https://www.twitch.tv/shroud/videos"));
        assert!(is_live("https://www.twitch.tv/shroud"));
        assert!(is_live("https://kick.com/xqc"));
        assert!(!is_live("https://kick.com/xqc?clip=1"));
        assert!(is_live("https://www.youtube.com/@x/live"));
        assert!(!is_live("https://www.youtube.com/watch?v=x"));
    }

    #[test]
    fn instagram_links() {
        for (url, user, section) in [
            ("https://www.instagram.com/usuario/", "usuario", "posts"),
            ("https://www.instagram.com/usuario/reels/", "usuario", "reels"),
            ("https://www.instagram.com/usuario/tagged/", "usuario", "tagged"),
            ("https://instagram.com/natgeo", "natgeo", "posts"),
        ] {
            assert_eq!(instagram_profile(url), Some((user.into(), section.into())), "{url}");
            assert!(is_collection(url));
        }
        for url in [
            "https://www.instagram.com/p/C1abcDEF/",
            "https://www.instagram.com/reel/C1abcDEF/",
            "https://www.instagram.com/stories/usuario/123/",
            "https://www.instagram.com/explore/",
            "https://www.instagram.com/usuario/live",
        ] {
            assert_eq!(instagram_profile(url), None, "{url}");
            assert!(!is_collection(url), "{url}");
        }
        assert_eq!(
            with_section("https://www.instagram.com/usuario/", "reels"),
            "https://www.instagram.com/usuario/reels/"
        );
        assert_eq!(section_from_url("https://www.instagram.com/usuario/tagged/").as_deref(), Some("tagged"));
    }

    #[test]
    fn section_rewrite() {
        assert_eq!(
            with_section("https://www.youtube.com/@x/videos", "shorts"),
            "https://www.youtube.com/@x/shorts"
        );
        assert_eq!(with_section("https://kick.com/xqc/videos", "clips"), "https://kick.com/xqc/clips");
        assert_eq!(section_from_url("https://www.youtube.com/@x/streams").as_deref(), Some("streams"));
    }

    #[test]
    fn formats() {
        assert_eq!(bytes(0.0), "");
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(1536.0 * 1024.0), "1,5 MB");
        assert_eq!(clock(Some(45.0)), "45 s");
        assert_eq!(clock(Some(187.0)), "3:07");
        assert_eq!(clock(Some(3723.0)), "1:02:03");
        assert_eq!(clock(None), "");
        assert_eq!(stamp(5.0), "0:05");
        assert_eq!(mbps(1_000_000.0), "8,0 Mb/s");
        assert_eq!(title_key("¡Camión Rojo!"), "camionrojo");
    }
}

#[cfg(test)]
mod platform_tests {
    use super::platform;

    #[test]
    fn colors_follow_the_link() {
        assert_eq!(platform("https://www.twitch.tv/ibai").unwrap().name, "Twitch");
        assert_eq!(platform("kick.com/xqc").unwrap().rgb, 0x53fc18);
        assert_eq!(platform("https://youtu.be/abc").unwrap().name, "YouTube");
        assert!(platform("https://example.com/live").is_none());
        assert!(platform("https://notkick.com/a").is_none());
        assert!(platform("").is_none());
    }
}

#[cfg(test)]
mod other_sites_tests {
    use super::*;

    #[test]
    fn other_platforms_are_named_and_sorted_into_tabs() {
        let name = |u| platform(u).map(|p| p.name);
        assert_eq!(name("https://vimeo.com/76979871"), Some("Vimeo"));
        assert_eq!(name("https://live.bilibili.com/3"), Some("Bilibili"));
        assert_eq!(name("https://chzzk.naver.com/live/abc123"), Some("CHZZK"));
        assert_eq!(name("https://framatube.org/c/blender_open_movies/videos"), Some("PeerTube"));
        assert!(is_collection("https://odysee.com/@veritasium:f"));
        assert!(is_collection("https://rutube.ru/channel/23704195/"));
        assert!(!is_collection("https://vimeo.com/76979871"));
        assert!(is_live("https://www.huya.com/11342412"));
        assert!(!is_live("https://www.bilibili.com/video/BV1xx411c7mD"));
    }
}
