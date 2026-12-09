//! Self-update from GitHub releases. Every launch Oval asks GitHub for the
//! latest release; when it is newer the user is asked, never forced.
//!
//! | Package          | How it updates                                         |
//! | ---------------- | ------------------------------------------------------ |
//! | Windows exe      | downloads the new exe, swaps it in place, restarts     |
//! | Linux AppImage   | downloads the new AppImage over `$APPIMAGE`, restarts  |
//! | Flatpak          | cannot replace itself: Oval says `flatpak update ...`  |
//! | anything else    | opens the release page                                 |
//!
//! Every file is checked against the release's SHA256SUMS before use.

use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const REPO: &str = "xXKuroiKenshiXx/Oval";
pub const FLATPAK_ID: &str = "io.github.xxkuroikenshixx.oval";

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    WindowsExe,
    AppImage,
    Flatpak,
    Other,
}

pub fn kind() -> Kind {
    if std::env::var_os("FLATPAK_ID").is_some() {
        Kind::Flatpak
    } else if std::env::var_os("APPIMAGE").is_some() {
        Kind::AppImage
    } else if cfg!(windows) {
        Kind::WindowsExe
    } else {
        Kind::Other
    }
}

/// "v1.2.0" / "1.2" -> (1, 2, 0). Pre-release tails are ignored.
pub fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    let major = it.next()?.ok()?;
    let minor = it.next().unwrap_or(Ok(0)).ok()?;
    let patch = it.next().unwrap_or(Ok(0)).ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

/// The release file for this kind of install, if the release has one.
pub fn pick_asset(kind: Kind, assets: &[Asset]) -> Option<&Asset> {
    let find = |pred: &dyn Fn(&str) -> bool| assets.iter().find(|a| pred(&a.name.to_ascii_lowercase()));
    match kind {
        Kind::WindowsExe => find(&|n| n.ends_with(".exe") && n.contains("windows") && !n.contains("setup")),
        Kind::AppImage => find(&|n| n.ends_with(".appimage") && (n.contains("x86_64") || n.contains("amd64"))),
        Kind::Flatpak | Kind::Other => None,
    }
}

/// The hash of `name` in a "hash  name" SHA256SUMS file.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut p = l.split_whitespace();
        let (h, n) = (p.next()?, p.next()?);
        (n.trim_start_matches('*') == name && h.len() == 64).then(|| h.to_ascii_lowercase())
    })
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("OvalX/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap_or_default()
}

pub async fn latest() -> Result<Release, String> {
    client()
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json::<Release>()
        .await
        .map_err(|e| e.to_string())
}

/// `oval --update`: install the newer release without opening the window.
pub async fn run_cli() -> Result<String, String> {
    let current = env!("CARGO_PKG_VERSION");
    let release = latest().await?;
    if !is_newer(&release.tag_name, current) {
        return Ok(lf!("Oval {current} está al día", "Oval {current} is up to date"));
    }
    let Some(asset) = pick_asset(kind(), &release.assets) else {
        let url = &release.html_url;
        return Ok(lf!("Hay una versión nueva: {url}", "A new version is available: {url}"));
    };
    install(&release, asset).await?;
    let tag = &release.tag_name;
    Ok(lf!("Actualizado a {tag}", "Updated to {tag}"))
}

/// Downloads `asset`, checks it against the release's SHA256SUMS and puts
/// it in place of the running program. Returns the path to start.
pub async fn install(release: &Release, asset: &Asset) -> Result<PathBuf, String> {
    use futures_util::StreamExt;
    use sha2::{Digest, Sha256};
    let sums = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS"))
        .ok_or(tl!("La versión nueva no publica SHA256SUMS; no se actualiza sin verificar", "The new version has no SHA256SUMS; no update without verification"))?;
    let sums = client()
        .get(&sums.browser_download_url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let want = sum_for(&sums, &asset.name).ok_or(tl!("SHA256SUMS no incluye este archivo", "SHA256SUMS does not list this file"))?;
    let mut resp = client()
        .get(&asset.browser_download_url)
        .timeout(std::time::Duration::from_secs(600))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .bytes_stream();
    let target = match kind() {
        Kind::AppImage => PathBuf::from(std::env::var_os("APPIMAGE").ok_or(tl!("Sin APPIMAGE", "No APPIMAGE"))?),
        _ => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    let part = target.with_extension("update");
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    while let Some(chunk) = resp.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        hash.update(&chunk);
        std::io::Write::write_all(&mut file, &chunk).map_err(|e| e.to_string())?;
    }
    drop(file);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != want {
        let _ = std::fs::remove_file(&part);
        return Err(tl!("La descarga no coincide con SHA256SUMS; no se instaló", "The download does not match SHA256SUMS; not installed").into());
    }
    swap(&part, &target)?;
    Ok(target)
}

/// A running exe cannot be overwritten on Windows, but it can be renamed:
/// move it aside, put the new one in its place.
fn swap(new: &Path, target: &Path) -> Result<(), String> {
    let old = target.with_extension("old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(target, &old).map_err(|e| lf!("No se pudo reemplazar: {e}", "Could not replace: {e}"))?;
    if let Err(e) = std::fs::rename(new, target) {
        let _ = std::fs::rename(&old, target);
        return Err(lf!("No se pudo reemplazar: {e}", "Could not replace: {e}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

/// Removes the previous exe left by an update (it was in use at the time).
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(name: &str) -> Asset {
        Asset { name: name.into(), browser_download_url: format!("https://x/{name}") }
    }

    #[test]
    fn versions() {
        assert!(is_newer("v1.0.1", "1.0.0"));
        assert!(is_newer("v1.1", "1.0.9"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v0.5.5", "1.0.0"));
        assert!(!is_newer("nightly", "1.0.0"));
        assert_eq!(parse_version("v2.3.4-rc.1"), Some((2, 3, 4)));
    }

    #[test]
    fn picks_the_file_for_each_install() {
        let assets = vec![
            a("OvalX-1.1.0-windows-x64.exe"),
            a("OvalX-1.1.0-windows-x64-setup.exe"),
            a("OvalX-1.1.0-x86_64.AppImage"),
            a("OvalX-1.1.0-amd64.deb"),
            a("SHA256SUMS"),
        ];
        assert_eq!(pick_asset(Kind::WindowsExe, &assets).unwrap().name, "OvalX-1.1.0-windows-x64.exe");
        assert_eq!(pick_asset(Kind::AppImage, &assets).unwrap().name, "OvalX-1.1.0-x86_64.AppImage");
        assert!(pick_asset(Kind::Flatpak, &assets).is_none(), "flatpak updates through flatpak");
    }

    #[test]
    fn sums() {
        let h = "a".repeat(64);
        let s = format!("{h}  OvalX-1.1.0-x86_64.AppImage\n{}  other\n", "b".repeat(64));
        assert_eq!(sum_for(&s, "OvalX-1.1.0-x86_64.AppImage"), Some(h));
        assert_eq!(sum_for(&s, "missing"), None);
    }
}
