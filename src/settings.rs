use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub concurrency: u32,
    /// Where downloads go; `None` means `Downloads\Oval`.
    pub folder: Option<PathBuf>,
    /// Video container: "mp4" (default), "mkv" or "webm".
    pub container: String,
    /// Audio format: "mp3" (default), "m4a", "opus", "wav" or "flac".
    pub audio_format: String,
    /// A Netscape cookies.txt exported by the user, passed to yt-dlp. Oval
    /// never asks for or stores passwords.
    pub cookies: Option<PathBuf>,
    /// Performance profile: "light", "balanced" (default) or "max".
    pub profile: String,
    /// AI models for drawn content (Anime4K / anime Real-ESRGAN, rife-anime).
    pub ai_anime: bool,
    /// Which AI upscaler: anime4k, realesrgan or realcugan.
    pub ai_upscaler: String,
    /// oval (the floating ellipse) or window (a regular square window).
    pub window_style: String,
    /// Interface sounds (finished download, selection).
    pub sounds: bool,
    /// App icon: "oval" (official) or "circle".
    pub icon: String,
    /// "auto" follows the system; "es" or "en" force it.
    pub language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            concurrency: 3,
            folder: None,
            container: "mp4".into(),
            audio_format: "mp3".into(),
            cookies: None,
            profile: "balanced".into(),
            ai_anime: false,
            ai_upscaler: "anime4k".into(),
            window_style: "oval".into(),
            sounds: true,
            icon: "oval".into(),
            language: "auto".into(),
        }
    }
}

pub struct Store(pub Mutex<Settings>);

fn file(app: &AppHandle) -> Option<PathBuf> {
    // Portable copies and tests can keep their settings elsewhere.
    #[cfg(desktop)]
    if let Some(dir) = std::env::var_os("OVAL_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join("settings.json"));
    }
    #[cfg(desktop)]
    let _ = app;
    #[cfg(desktop)]
    return Some(dirs::config_dir()?.join("Oval").join("settings.json"));
    #[cfg(mobile)]
    return Some(app.path().app_config_dir().ok()?.join("settings.json"));
}

pub fn load(app: &AppHandle) -> Settings {
    file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        // Notepad and PowerShell 5.1 save UTF-8 with a BOM, which serde rejects.
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

pub fn get(app: &AppHandle) -> Settings {
    app.state::<Store>().0.lock().unwrap().clone()
}

pub fn update(app: &AppHandle, f: impl FnOnce(&mut Settings)) -> Settings {
    let store = app.state::<Store>();
    let mut s = store.0.lock().unwrap();
    f(&mut s);
    if let Some(path) = file(app) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Temp file + rename: a crash mid-write never leaves half a file.
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&*s).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    s.clone()
}
