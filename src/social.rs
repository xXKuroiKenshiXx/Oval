//! Instagram and X/Twitter profiles, which yt-dlp cannot list. gallery-dl
//! (optional, installed only when the user agrees) reads the profile with the
//! user's own cookies; each video is then downloaded by yt-dlp as usual.

use serde_json::Value;

use crate::channel::Entry;

/// Returned when the listing needs gallery-dl and it is not installed yet.
pub const NEEDS_READER: &str = "needs-gallery-dl";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Site {
    Instagram,
    X,
}

/// `instagram.com/name` or `x.com/name`: a profile, not a post.
pub fn profile(url: &str) -> Option<(Site, String)> {
    let rest = url.trim().split_once("://").map_or(url.trim(), |r| r.1);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("mobile.")).unwrap_or(&host);
    let site = match host {
        "instagram.com" => Site::Instagram,
        "x.com" | "twitter.com" => Site::X,
        _ => return None,
    };
    let path = path.split(['?', '#']).next()?.trim_matches('/');
    let mut parts = path.split('/');
    let name = parts.next()?;
    let section = parts.next();
    let reserved = ["p", "reel", "reels", "tv", "stories", "explore", "i", "home", "search", "hashtag"];
    let valid = !name.is_empty()
        && !reserved.contains(&name)
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
    let known = section.is_none_or(|s| matches!(s, "reels" | "posts" | "media"));
    (valid && known && parts.next().is_none()).then(|| (site, name.to_string()))
}

/// The page gallery-dl reads for a profile.
fn listing_url(site: Site, name: &str) -> String {
    match site {
        Site::Instagram => format!("https://www.instagram.com/{name}/posts/"),
        Site::X => format!("https://x.com/{name}/media"),
    }
}

/// The videos in `gallery-dl -j` output: `[[3, file_url, {metadata}], …]`.
pub fn videos(site: Site, name: &str, json: &Value) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for item in json.as_array().into_iter().flatten() {
        let Some(meta) = item.as_array().filter(|a| a.first().and_then(Value::as_u64) == Some(3)).and_then(|a| a.get(2)) else {
            continue;
        };
        let text = |k: &str| meta.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
        if !matches!(text("extension"), Some("mp4" | "webm" | "mov")) {
            continue;
        }
        let number = |k: &str| meta.get(k).and_then(|v| v.as_u64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_string)));
        let (id, url) = match site {
            Site::Instagram => {
                let Some(url) = text("post_url") else { continue };
                (number("media_id").unwrap_or_else(|| url.to_string()), url.to_string())
            }
            Site::X => {
                let Some(id) = number("tweet_id") else { continue };
                (id.clone(), format!("https://x.com/{name}/status/{id}"))
            }
        };
        if out.iter().any(|e| e.url == url) {
            continue;
        }
        let title: String = text("description")
            .or_else(|| text("content"))
            .unwrap_or("Video")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(120)
            .collect();
        out.push(Entry {
            id,
            url,
            title,
            duration: meta.get("duration").and_then(Value::as_f64),
            thumbnail: text("display_url").filter(|t| t.starts_with("http")).map(str::to_string),
        });
    }
    out
}

#[cfg(desktop)]
mod run {
    use super::*;
    use std::path::PathBuf;
    use tauri::AppHandle;

    const RELEASE: &str = "https://codeberg.org/mikf/gallery-dl/releases/download/v1.32.22";
    const ASSET: &str = if cfg!(windows) { "gallery-dl.exe" } else { "gallery-dl.bin" };

    fn exe() -> PathBuf {
        crate::tools::bin_dir().join("gallery-dl").join(ASSET)
    }

    pub fn installed() -> bool {
        exe().is_file()
    }

    /// Downloads gallery-dl and checks it against the release's SHA256SUMS.
    pub async fn install(app: &AppHandle) -> Result<(), String> {
        let sums = reqwest::get(format!("{RELEASE}/SHA256SUMS"))
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| lf!("No se pudo descargar: {e}", "Could not download: {e}"))?
            .text()
            .await
            .map_err(|e| e.to_string())?;
        let hash = sums
            .lines()
            .find_map(|l| {
                let (h, n) = l.split_once(char::is_whitespace)?;
                (n.trim().trim_start_matches('*') == ASSET).then(|| h.to_ascii_lowercase())
            })
            .ok_or(tl!("La versión de gallery-dl no publica su verificación", "This gallery-dl release has no checksum"))?;
        crate::tools::install_pinned(app, &format!("{RELEASE}/{ASSET}"), &hash, &exe(), tl!("Instalando lector de perfiles", "Installing profile reader")).await
    }

    pub async fn list(app: &AppHandle, url: &str) -> Result<(String, Vec<Entry>), String> {
        let (site, name) = profile(url).ok_or(tl!("No es un perfil", "Not a profile"))?;
        if !installed() {
            return Err(NEEDS_READER.into());
        }
        let cookies = crate::settings::get(app)
            .cookies
            .filter(|p| p.is_file())
            .ok_or(tl!("Para listar este perfil hace falta tu sesión: Ajustes › Videos con cuenta (cookies.txt).", "Listing this profile needs your session: Settings › Account videos (cookies.txt)."))?;
        let mut cmd = tokio::process::Command::new(exe());
        cmd.args(["--config-ignore", "-j", "--range", "1-300", "--cookies"])
            .arg(cookies)
            .arg("--")
            .arg(listing_url(site, &name))
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // no console window
        let out = tokio::time::timeout(std::time::Duration::from_secs(180), cmd.output())
            .await
            .map_err(|_| tl!("El sitio tardó demasiado en responder", "The site took too long to answer"))?
            .map_err(|e| e.to_string())?;
        let json: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let found = videos(site, &name, &json);
        if found.is_empty() {
            let err = String::from_utf8_lossy(&out.stderr);
            let last = err.lines().rev().find(|l| l.contains("[error]")).unwrap_or("");
            return Err(if last.is_empty() {
                tl!("No se encontraron vídeos en ese perfil", "No videos found on that profile").into()
            } else {
                lf!("El sitio no entregó la lista (¿cookies vencidas?): {last}", "The site did not return the list (expired cookies?): {last}")
            });
        }
        Ok((name, found))
    }
}

#[cfg(desktop)]
pub use run::{install, list};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recognizes_profiles_but_not_posts() {
        assert_eq!(profile("https://www.instagram.com/nasa/"), Some((Site::Instagram, "nasa".into())));
        assert_eq!(profile("x.com/NASA/media"), Some((Site::X, "NASA".into())));
        assert_eq!(profile("https://twitter.com/nasa?s=20"), Some((Site::X, "nasa".into())));
        assert_eq!(profile("https://instagram.com/p/abc123/"), None);
        assert_eq!(profile("https://x.com/nasa/status/1"), None);
        assert_eq!(profile("https://youtube.com/@nasa"), None);
    }

    #[test]
    fn keeps_one_entry_per_video_post() {
        let json = json!([
            [2, {}],
            [3, "u1", {"extension": "mp4", "tweet_id": 5, "content": "hola\nmundo"}],
            [3, "u2", {"extension": "mp4", "tweet_id": 5}],
            [3, "u3", {"extension": "jpg", "tweet_id": 6}]
        ]);
        let v = videos(Site::X, "nasa", &json);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].url, "https://x.com/nasa/status/5");
        assert_eq!(v[0].title, "hola mundo");
        let ig = json!([[3, "u", {"extension": "mp4", "post_url": "https://www.instagram.com/p/Z/", "media_id": "9"}]]);
        assert_eq!(videos(Site::Instagram, "nasa", &ig)[0].id, "9");
    }
}
