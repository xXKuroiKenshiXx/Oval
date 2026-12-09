//! Locates (and on first run fetches) the download engine: yt-dlp and FFmpeg.
//!
//! Everything lives in the user's local data dir (`%LOCALAPPDATA%\Oval\bin`,
//! `~/.local/share/Oval/bin`). yt-dlp is the "onedir" build because it starts
//! several times faster than the single-file one, which matters when many
//! downloads are queued. A system FFmpeg is used when there is one.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use futures_util::StreamExt;
use tauri::AppHandle;

use crate::engine::emit;
use tokio::sync::Mutex;

const YTDLP_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const UPDATE_EVERY: Duration = Duration::from_secs(60 * 60 * 24);

#[cfg(windows)]
mod target {
    pub const YTDLP_ARCHIVE: &str =
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_win.zip";
    pub const YTDLP_NAMES: &[&str] = &["yt-dlp.exe"];
    pub const FFMPEG_ARCHIVE: &str =
        "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl-shared.zip";
    pub const FFMPEG: &str = "ffmpeg.exe";
    pub const DENO_ARCHIVE: &str =
        "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip";
    pub const DENO: &str = "deno.exe";
}

#[cfg(not(windows))]
mod target {
    pub const YTDLP_ARCHIVE: &str =
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux.zip";
    pub const YTDLP_NAMES: &[&str] = &["yt-dlp_linux", "yt-dlp"];
    pub const FFMPEG_ARCHIVE: &str =
        "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz";
    pub const FFMPEG: &str = "ffmpeg";
    pub const DENO_ARCHIVE: &str =
        "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip";
    pub const DENO: &str = "deno";
}

pub use target::FFMPEG;

#[derive(Clone, Debug)]
pub struct Tools {
    pub ytdlp: PathBuf,
    /// `None` when ffmpeg is already reachable through PATH.
    pub ffmpeg_dir: Option<PathBuf>,
    /// Deno fetched by Oval, when the system has none. yt-dlp needs a
    /// JavaScript runtime to solve YouTube's player challenges.
    pub deno: Option<PathBuf>,
}

impl Tools {
    pub fn ffmpeg(&self) -> PathBuf {
        match &self.ffmpeg_dir {
            Some(dir) => dir.join(FFMPEG),
            None => PathBuf::from(FFMPEG),
        }
    }
}

static TOOLS: Mutex<Option<Tools>> = Mutex::const_new(None);
pub fn bin_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Oval")
        .join("bin")
}

fn find_ytdlp(home: &Path) -> Option<PathBuf> {
    target::YTDLP_NAMES.iter().find_map(|n| find_exe(home, n))
}

/// Returns the tools, downloading whatever is missing. Concurrent callers wait
/// on the same lock, so the engine is only fetched once.
pub async fn ensure(app: &AppHandle) -> Result<Tools, String> {
    let mut guard = TOOLS.lock().await;
    if let Some(t) = guard.as_ref() {
        return Ok(t.clone());
    }
    let dir = bin_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;

    // The published engine builds do not run on FreeBSD: use the ports.
    if cfg!(target_os = "freebsd") {
        let ytdlp = which("yt-dlp").ok_or(tl!("Instala el motor: pkg install yt-dlp ffmpeg", "Install the engine: pkg install yt-dlp ffmpeg"))?;
        if which(FFMPEG).is_none() {
            return Err(tl!("Instala FFmpeg: pkg install ffmpeg", "Install FFmpeg: pkg install ffmpeg").into());
        }
        let tools = Tools { ytdlp, ffmpeg_dir: None, deno: None };
        *guard = Some(tools.clone());
        emit(app, true, "Listo", None);
        return Ok(tools);
    }

    let ytdlp_home = dir.join("yt-dlp");
    let mut ytdlp = find_ytdlp(&ytdlp_home);
    if ytdlp.is_none() {
        emit(app, false, tl!("Preparando motor", "Preparing engine"), Some(0.0));
        match install(
            app,
            target::YTDLP_ARCHIVE,
            &ytdlp_home,
            |_| true,
            tl!("Preparando motor", "Preparing engine"),
        )
        .await
        {
            Ok(()) => {
                ytdlp = find_ytdlp(&ytdlp_home);
                if let Ok(tag) = latest_tag().await {
                    let _ = std::fs::write(dir.join("yt-dlp.version"), tag);
                }
            }
            Err(e) => {
                // Offline on first run: fall back to a system copy if there is one.
                ytdlp = which(if cfg!(windows) {
                    "yt-dlp.exe"
                } else {
                    "yt-dlp"
                });
                if ytdlp.is_none() {
                    emit(app, false, tl!("Sin conexión para preparar el motor", "No connection to prepare the engine"), None);
                    return Err(e);
                }
            }
        }
    }
    let ytdlp = ytdlp.ok_or(tl!("yt-dlp no encontrado", "yt-dlp not found"))?;

    let ffmpeg_home = dir.join("ffmpeg");
    let ffmpeg_dir = if let Some(p) = find_exe(&ffmpeg_home, FFMPEG) {
        p.parent().map(Path::to_path_buf)
    } else if which(FFMPEG).is_some() {
        None
    } else {
        emit(app, false, tl!("Preparando FFmpeg", "Preparing FFmpeg"), Some(0.0));
        let keep = |name: &str| {
            let lower = name.to_ascii_lowercase();
            let file = lower.rsplit('/').next().unwrap_or("");
            lower.contains("/bin/")
                && (file.ends_with(".exe")
                    || file.ends_with(".dll")
                    || file == "ffmpeg"
                    || file == "ffprobe")
        };
        install(
            app,
            target::FFMPEG_ARCHIVE,
            &ffmpeg_home,
            keep,
            tl!("Preparando FFmpeg", "Preparing FFmpeg"),
        )
        .await?;
        find_exe(&ffmpeg_home, FFMPEG).and_then(|p| p.parent().map(Path::to_path_buf))
    };

    let deno = find_exe(&dir.join("deno"), target::DENO);
    let tools = Tools {
        ytdlp,
        ffmpeg_dir,
        deno,
    };
    *guard = Some(tools.clone());
    emit(app, true, "Listo", None);
    Ok(tools)
}

/// Refreshes the managed yt-dlp once a day. Sites change constantly and an old
/// extractor is the most common reason a download fails.
pub async fn update_in_background(app: AppHandle) {
    ensure_js_runtime(&app).await;
    let dir = bin_dir();
    let stamp = dir.join("yt-dlp.version");
    let fresh = std::fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < UPDATE_EVERY);
    let home = dir.join("yt-dlp");
    if fresh || find_ytdlp(&home).is_none() {
        return;
    }
    let Ok(tag) = latest_tag().await else { return };
    let current = std::fs::read_to_string(&stamp).unwrap_or_default();
    if current.trim() == tag {
        let _ = std::fs::write(&stamp, &tag); // touch
        return;
    }
    // Hold the lock so no download starts against a half-replaced engine.
    let mut guard = TOOLS.lock().await;
    let staging = dir.join("yt-dlp.new");
    let _ = std::fs::remove_dir_all(&staging);
    if install(
        &app,
        target::YTDLP_ARCHIVE,
        &staging,
        |_| true,
        tl!("Actualizando motor", "Updating engine"),
    )
    .await
    .is_ok()
    {
        let old = dir.join("yt-dlp.old");
        let _ = std::fs::remove_dir_all(&old);
        if std::fs::rename(&home, &old).is_ok() && std::fs::rename(&staging, &home).is_ok() {
            let _ = std::fs::remove_dir_all(&old);
            let _ = std::fs::write(&stamp, &tag);
            if let (Some(t), Some(p)) = (guard.as_mut(), find_ytdlp(&home)) {
                t.ytdlp = p;
            }
        } else if !home.exists() {
            let _ = std::fs::rename(&old, &home);
        }
    }
    let _ = std::fs::remove_dir_all(&staging);
    emit(&app, guard.is_some(), "Listo", None);
}

/// Fetches Deno in the background if neither Deno nor Node is installed.
/// Without a JavaScript runtime YouTube hides formats and blocks sooner.
async fn ensure_js_runtime(app: &AppHandle) {
    let node = if cfg!(windows) { "node.exe" } else { "node" };
    if cfg!(target_os = "freebsd") || which(target::DENO).is_some() || which(node).is_some() {
        return;
    }
    let home = bin_dir().join("deno");
    if find_exe(&home, target::DENO).is_none() {
        let keep = |name: &str| name.rsplit('/').next() == Some(target::DENO);
        if install(app, target::DENO_ARCHIVE, &home, keep, tl!("Preparando motor", "Preparing engine"))
            .await
            .is_err()
        {
            return;
        }
    }
    let mut guard = TOOLS.lock().await;
    if let (Some(t), Some(p)) = (guard.as_mut(), find_exe(&home, target::DENO)) {
        t.deno = Some(p);
    }
    emit(app, guard.is_some(), "Listo", None);
}

async fn latest_tag() -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
    }
    let r: Release = client()
        .get(YTDLP_API)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(r.tag_name)
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Oval/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// Downloads an archive into memory with progress events and extracts the
/// entries accepted by `keep` into `dest`, flattening FFmpeg's `bin/` folder.
async fn install(
    app: &AppHandle,
    url: &str,
    dest: &Path,
    keep: impl Fn(&str) -> bool + Send + 'static,
    label: &str,
) -> Result<(), String> {
    let resp = client()
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let total = resp.content_length().unwrap_or(0) as f64;
    let mut bytes = Vec::with_capacity(total as usize);
    let mut stream = resp.bytes_stream();
    let mut last = 0.0;
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.map_err(|e| e.to_string())?);
        if total > 0.0 {
            let p = bytes.len() as f64 / total;
            if p - last > 0.01 {
                last = p;
                emit(app, false, label, Some(p));
            }
        }
    }

    verify(url, &bytes).await?;
    let dest = dest.to_path_buf();
    let tar_xz = url.ends_with(".tar.xz");
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        if tar_xz {
            extract_tar_xz(&bytes, &dest, &keep)
        } else {
            extract_zip(bytes, &dest, &keep)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Downloads a release with a hash pinned in the code (for projects that
/// publish none) and installs it next to `exe`: a zip is extracted, anything
/// else is saved as `exe` itself (an AppImage). Nothing is written on mismatch.
pub async fn install_pinned(app: &AppHandle, url: &str, sha256: &str, exe: &Path, label: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let resp = client()
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| lf!("No se pudo descargar: {e}", "Could not download: {e}"))?;
    let total = resp.content_length().unwrap_or(0) as f64;
    let mut bytes = Vec::with_capacity(total as usize);
    let mut stream = resp.bytes_stream();
    let mut last = 0.0;
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.map_err(|e| e.to_string())?);
        if total > 0.0 && bytes.len() as f64 / total - last > 0.01 {
            last = bytes.len() as f64 / total;
            emit(app, false, label, Some(last));
        }
    }
    let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got != sha256 {
        return Err(tl!("La descarga no coincide con la versión probada; no se instaló", "The download does not match the tested version; not installed").into());
    }
    let dir = exe.parent().ok_or(tl!("Ruta inválida", "Invalid path"))?.to_path_buf();
    let exe = exe.to_path_buf();
    let zip = url.ends_with(".zip");
    let result = tokio::task::spawn_blocking(move || -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        if zip {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
            archive.extract(&dir).map_err(|e| e.to_string())
        } else {
            std::fs::write(&exe, &bytes).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    emit(app, true, "Listo", None);
    result
}

/// Where each project publishes the SHA-256 of a release asset.
fn checksum_url(url: &str) -> Option<String> {
    let (base, name) = url.rsplit_once('/')?;
    if url.contains("/yt-dlp/yt-dlp/") {
        Some(format!("{base}/SHA2-256SUMS"))
    } else if url.contains("/yt-dlp/FFmpeg-Builds/") {
        Some(format!("{base}/checksums.sha256"))
    } else if url.contains("/denoland/deno/") {
        Some(format!("{base}/{name}.sha256sum"))
    } else {
        None
    }
}

/// The hash for `name` in a sums file: the "hash  name" line, or, for a
/// single-asset file (Deno prints Get-FileHash output), its only hash.
fn expected_hash(sums: &str, name: &str) -> Option<String> {
    let is_hash = |w: &str| w.len() == 64 && w.bytes().all(|b| b.is_ascii_hexdigit());
    for line in sums.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(h), Some(n)) = (parts.next(), parts.next()) {
            if is_hash(h) && n.trim_start_matches('*') == name {
                return Some(h.to_ascii_lowercase());
            }
        }
    }
    let all: Vec<&str> = sums
        .split(|c: char| !c.is_ascii_hexdigit())
        .filter(|w| is_hash(w))
        .collect();
    (all.len() == 1).then(|| all[0].to_ascii_lowercase())
}

/// Refuses an engine archive whose SHA-256 does not match the one its
/// project published. Nothing is extracted from a mismatching download.
async fn verify(url: &str, bytes: &[u8]) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let Some(sums_url) = checksum_url(url) else {
        return Err(lf!("Sin suma de verificación conocida para {url}", "No known checksum for {url}"));
    };
    let sums = client()
        .get(&sums_url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| lf!("No se pudo verificar la descarga: {e}", "Could not verify the download: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let name = url.rsplit('/').next().unwrap_or_default();
    let want = expected_hash(&sums, name).ok_or(tl!("La suma publicada no incluye este archivo", "The published checksums do not list this file"))?;
    let got: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got == want {
        Ok(())
    } else {
        Err(tl!("La descarga del motor no coincide con la suma publicada; no se instaló", "The engine download does not match its published checksum; not installed").into())
    }
}

/// Where an archive entry lands: FFmpeg's `.../bin/x` becomes `x`.
fn entry_path(dest: &Path, name: &str) -> Option<PathBuf> {
    let rel = match name.find("/bin/") {
        Some(at) => PathBuf::from(&name[at + 5..]),
        None => PathBuf::from(name),
    };
    let safe = rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    (safe && !rel.as_os_str().is_empty()).then(|| dest.join(rel))
}

fn write_entry(
    out: &Path,
    reader: &mut impl std::io::Read,
    mode: Option<u32>,
) -> Result<(), String> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut w = std::fs::File::create(out).map_err(|e| e.to_string())?;
    std::io::copy(reader, &mut w).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(out, std::fs::Permissions::from_mode(mode | 0o600));
    }
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
}

fn extract_zip(bytes: Vec<u8>, dest: &Path, keep: &dyn Fn(&str) -> bool) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().replace('\\', "/");
        if file.is_dir() || !keep(&name) {
            continue;
        }
        let Some(out) = entry_path(dest, &name) else {
            continue;
        };
        let mode = file.unix_mode();
        write_entry(&out, &mut file, mode)?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn extract_tar_xz(bytes: &[u8], dest: &Path, keep: &dyn Fn(&str) -> bool) -> Result<(), String> {
    let mut tar_bytes = Vec::new();
    lzma_rs::xz_decompress(&mut std::io::Cursor::new(bytes), &mut tar_bytes)
        .map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(std::io::Cursor::new(tar_bytes));
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = entry
            .path()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        if !keep(&name) {
            continue;
        }
        let Some(out) = entry_path(dest, &name) else {
            continue;
        };
        let mode = entry.header().mode().ok();
        write_entry(&out, &mut entry, mode)?;
    }
    Ok(())
}

#[cfg(windows)]
fn extract_tar_xz(_: &[u8], _: &Path, _: &dyn Fn(&str) -> bool) -> Result<(), String> {
    Err("tar.xz is not used on Windows".into())
}

/// Finds `exe` directly in `dir` or one level below it.
fn find_exe(dir: &Path, exe: &str) -> Option<PathBuf> {
    let direct = dir.join(exe);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let p = e.path().join(exe);
        p.is_file().then_some(p)
    })
}

fn which(exe: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join(exe))
            .find(|p| p.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::{checksum_url, entry_path, expected_hash};
    use std::path::Path;

    #[test]
    fn checksum_sources_and_parsing() {
        assert_eq!(
            checksum_url("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_win.zip").unwrap(),
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS"
        );
        assert!(checksum_url("https://example.com/x.zip").is_none());
        let h = "f5b1b60670e58b85079603c2c86e4a55ca71f50247061322ed7eec193dd65ea5";
        let sums = format!("ff524d2f4765d60ad5c34b09516bbfcd33a9870b698649c12b22af56e2fbc117  yt-dlp_win_arm64.zip\n{h}  yt-dlp_win.zip\n");
        assert_eq!(expected_hash(&sums, "yt-dlp_win.zip").as_deref(), Some(h));
        assert_eq!(expected_hash(&sums, "other.zip"), None, "two hashes, no name match");
        let deno = format!("Algorithm : SHA256\nHash      : {}\nPath      : C:\\a\\deno.zip", h.to_uppercase());
        assert_eq!(expected_hash(&deno, "deno.zip").as_deref(), Some(h));
    }

    #[test]
    fn archive_paths_are_flattened_and_safe() {
        let d = Path::new("dest");
        assert_eq!(
            entry_path(d, "ffmpeg-x/bin/ffmpeg.exe"),
            Some(d.join("ffmpeg.exe"))
        );
        assert_eq!(
            entry_path(d, "_internal/a.dll"),
            Some(d.join("_internal/a.dll"))
        );
        assert_eq!(entry_path(d, "../evil"), None);
    }
}
