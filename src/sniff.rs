//! Last resort for pages yt-dlp does not know: look for a video address in
//! the page itself, so it can be downloaded with the page as referer.
//! Protected (DRM) players publish no usable address and stay unsupported.

/// What was found on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub media: String,
    pub title: Option<String>,
}

/// Best first: a playlist carries every quality, then whole files.
const KINDS: &[&str] = &[".m3u8", ".mpd", ".mp4", ".webm", ".flv", ".mov"];

/// The best video address written anywhere in `html` (tags, JSON, scripts).
pub fn find(html: &str, page: &str) -> Option<Found> {
    // Players embed addresses in JSON: "https:\/\/host\/v.m3u8?a=1&b=2".
    let text = html
        .replace("\\/", "/")
        .replace("\\u002F", "/")
        .replace("\\u002f", "/")
        .replace("\\u0026", "&")
        .replace("&amp;", "&");
    let mut best: Option<(usize, String)> = None;
    for token in text.split(|c: char| c.is_whitespace() || "\"'<>()[]{}|\\^`,".contains(c)) {
        let Some(url) = absolute(token, page) else { continue };
        let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
        let Some(rank) = KINDS.iter().position(|k| path.ends_with(k)) else { continue };
        if best.as_ref().is_none_or(|b| rank < b.0) {
            best = Some((rank, url));
        }
    }
    Some(Found { media: best?.1, title: title(&text) })
}

/// Full http(s) address of `token` as written in `page`.
fn absolute(token: &str, page: &str) -> Option<String> {
    // `src=//host/a.mp4` or `file:https://…` keep only the address.
    let start = token.find("http://").or_else(|| token.find("https://"));
    if let Some(at) = start {
        return Some(token[at..].to_string());
    }
    let (scheme, rest) = page.split_once("://")?;
    if let Some(r) = token.strip_prefix("//") {
        return Some(format!("{scheme}://{r}"));
    }
    if token.starts_with('/') {
        let host = rest.split(['/', '?', '#']).next()?;
        return Some(format!("{scheme}://{host}{token}"));
    }
    None
}

fn title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let start = open + lower[open..].find('>')? + 1;
    let end = start + lower[start..].find("</title")?;
    let t = html[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then(|| t.chars().take(120).collect())
}

/// A file name template for yt-dlp: no separators, no `%` fields.
pub fn file_name(title: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*%".contains(c) { ' ' } else { c })
        .take(120)
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches('.').trim();
    format!("{}.%(ext)s", if clean.is_empty() { "video" } else { clean })
}

#[cfg(desktop)]
pub async fn page(url: &str) -> Option<Found> {
    use futures_util::StreamExt;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .ok()?;
    let response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.ok()?);
        // A page, not a file: 4 MB is plenty.
        if bytes.len() > 4_000_000 {
            break;
        }
    }
    find(&String::from_utf8_lossy(&bytes), url)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://example.cn/watch/1";

    #[test]
    fn prefers_the_playlist_and_reads_escaped_json() {
        let html = r#"<title> Clase 3 </title><video src="/files/preview.mp4"></video>
            <script>var p={"url":"https:\/\/cdn.example.cn\/v\/index.m3u8?k=1&t=2"}</script>"#;
        let f = find(html, PAGE).unwrap();
        assert_eq!(f.media, "https://cdn.example.cn/v/index.m3u8?k=1&t=2");
        assert_eq!(f.title.as_deref(), Some("Clase 3"));
    }

    #[test]
    fn resolves_relative_addresses() {
        assert_eq!(find(r#"<source src="/a/b.mp4">"#, PAGE).unwrap().media, "https://example.cn/a/b.mp4");
        assert_eq!(find(r#"<source src="//cdn.x/b.webm">"#, PAGE).unwrap().media, "https://cdn.x/b.webm");
        assert!(find("<p>nothing.mp4.html here</p>", PAGE).is_none());
    }

    #[test]
    fn file_names_are_safe_templates() {
        assert_eq!(file_name("a/b: 100% \"x\"?"), "a b 100 x.%(ext)s");
        assert_eq!(file_name("..."), "video.%(ext)s");
    }
}
