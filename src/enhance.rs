//! AI enhancement after a download, for resolutions or frame rates the site
//! does not offer: Video2X (Real-ESRGAN / Anime4K upscaling, RIFE frame
//! interpolation) plus FFmpeg for exact sizes and lower frame rates.
//! Optional: the AI pack is downloaded only when the user agrees.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// What the user asked for beyond what the video has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Enhance {
    /// Target height ("2160" for 4K).
    pub height: Option<u32>,
    /// Target frame rate.
    pub fps: Option<u32>,
    /// Anime models for frame interpolation, for drawn content.
    pub anime: bool,
    /// Frame multiplier (2 doubles the frames) instead of a fixed `fps`.
    pub fps_mul: Option<u32>,
    /// anime4k (fast, sharpens), realesrgan (photographic detail) or
    /// realcugan (drawn content). Empty means Anime4K.
    pub upscaler: String,
}

/// The upscalers offered in Settings: (key, name, what it is good at).
pub const UPSCALERS: &[(&str, &str, &str)] = &[
    ("anime4k", "Anime4K", "rápido, nítido y limpio"),
    ("realesrgan", "Real-ESRGAN", "detalle fotográfico, lento"),
    ("realcugan", "Real-CUGAN", "dibujos y anime, lento"),
];

impl Enhance {
    /// The frame rate this asks for, given the video's own.
    pub fn target_fps(&self, fps: f64) -> Option<u32> {
        match self.fps_mul {
            Some(m) if m >= 2 => Some((fps * m as f64).round() as u32),
            _ => self.fps,
        }
    }
}

/// One step of the pipeline, decided before anything runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// AI upscale by an integer factor (Real-ESRGAN) or to a size (Anime4K).
    Upscale { scale: u32 },
    /// AI frame interpolation by an integer multiplier (RIFE).
    Interpolate { mul: u32 },
    /// Exact final size and frame rate, and the audio copied (FFmpeg).
    Finish { height: Option<u32>, fps: Option<u32> },
}

/// The steps that take a `w`x`h` video at `fps` to what `e` asks for. Empty
/// when the video already is what was asked.
pub fn plan(h: u32, fps: f64, e: &Enhance) -> Vec<Step> {
    let mut steps = Vec::new();
    let want_h = e.height.filter(|&t| t > h);
    let want_fps = e.target_fps(fps).filter(|&t| t > 0 && (t as f64 - fps).abs() > 0.5);
    if let Some(t) = want_h {
        let scale = t.div_ceil(h.max(1)).clamp(2, 4);
        steps.push(Step::Upscale { scale });
    }
    if let Some(t) = want_fps.filter(|&t| t as f64 > fps) {
        // 60 from 29.97 is x2, not x3: allow a hair of rounding.
        let mul = ((t as f64 / fps.max(1.0) - 0.01).ceil() as u32).clamp(2, 8);
        steps.push(Step::Interpolate { mul });
    }
    if want_h.is_some() || want_fps.is_some() {
        steps.push(Step::Finish { height: want_h, fps: want_fps });
    }
    steps
}

/// "4K 120 FPS" for the file name and messages.
pub fn label(e: &Enhance) -> String {
    let h = e.height.map(|h| match h {
        2160 => "4K".to_string(),
        4320 => "8K".to_string(),
        h => format!("{h}p"),
    });
    let f = match e.fps_mul {
        Some(m) if m >= 2 => Some(format!("x{m} FPS")),
        _ => e.fps.map(|f| format!("{f} FPS")),
    };
    [h, f].into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Size and frame rate from FFmpeg's banner: "..., 1280x720 [SAR ...], 30 fps".
pub fn parse_banner(text: &str) -> Option<(u32, u32, f64)> {
    let line = text.lines().find(|l| l.contains("Video:"))?;
    let (w, h) = line.split([',', ' ']).find_map(|tok| {
        let (a, b) = tok.split_once('x')?;
        Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
    })?;
    let fps = line
        .split(',')
        .find_map(|part| part.trim().strip_suffix(" fps")?.trim().parse::<f64>().ok())
        .unwrap_or(30.0);
    Some((w, h, fps))
}

#[cfg(desktop)]
pub use run::{ai_installed, install_ai, run};

/// Stub for builds without the desktop engine.
#[cfg(not(desktop))]
pub fn ai_installed() -> bool {
    false
}

#[cfg(desktop)]
mod run {
    use super::*;
    use tauri::AppHandle;
    use tokio::process::Command;

    fn exe() -> PathBuf {
        let dir = crate::tools::bin_dir().join("video2x");
        if cfg!(windows) {
            dir.join("video2x.exe")
        } else {
            dir.join("Video2X-x86_64.AppImage")
        }
    }

    pub fn ai_installed() -> bool {
        exe().is_file()
    }

    /// Downloads the pinned Video2X release and checks its SHA-256 (the
    /// project publishes no digests, so the hash of the tested build is kept).
    pub async fn install_ai(app: &AppHandle) -> Result<(), String> {
        #[cfg(windows)]
        const ASSET: (&str, &str) = (
            "https://github.com/k4yt3x/video2x/releases/download/6.4.0/video2x-windows-amd64.zip",
            "0337b6dcae2bad2fd13e43fbdb73ef728d2f6289f37cc3617e87ac3a1a5cf793",
        );
        #[cfg(not(windows))]
        const ASSET: (&str, &str) = (
            "https://github.com/k4yt3x/video2x/releases/download/6.4.0/Video2X-x86_64.AppImage",
            "8238fc38325107f0a08a140d069baee3db80c5ac7470b0a516cc683183f5f92d",
        );
        crate::tools::install_pinned(app, ASSET.0, ASSET.1, &exe(), tl!("Instalando mejoradores IA", "Installing AI enhancers")).await
    }

    /// Enhances `path`; returns the new file. The original is removed only
    /// once the enhanced one is complete.
    pub async fn run(
        app: &AppHandle,
        path: &Path,
        e: &Enhance,
        stage: impl Fn(String),
    ) -> Result<PathBuf, String> {
        let tools = crate::tools::ensure(app).await?;
        let ffmpeg = tools.ffmpeg();
        let banner = Command::new(&ffmpeg)
            .args(["-hide_banner", "-i"])
            .arg(path)
            .output()
            .await
            .map_err(|e| e.to_string())?;
        let (w, h, fps) = parse_banner(&String::from_utf8_lossy(&banner.stderr))
            .ok_or(tl!("No se pudo leer el video descargado", "Could not read the downloaded video"))?;
        // Without the optional AI pack (never installed behind the user's
        // back) only a lower frame rate can be honored.
        let reachable = if ai_installed() {
            e.clone()
        } else {
            Enhance { height: None, fps: e.fps.filter(|&f| (f as f64) < fps), fps_mul: None, ..e.clone() }
        };
        let e = &reachable;
        let steps = plan(h, fps, e);
        if steps.is_empty() {
            return Ok(path.to_path_buf());
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("mp4");
        let out = path.with_file_name(format!("{stem} [IA {}].{ext}", label(e)));
        let total = steps.len();
        let mut cur = path.to_path_buf();
        let mut temps = Vec::new();
        for (i, step) in steps.iter().enumerate() {
            let n = i + 1;
            let next = match step {
                Step::Finish { .. } => out.clone(),
                _ => {
                    let t = path.with_file_name(format!("{stem}.oval-ia{n}.mkv"));
                    temps.push(t.clone());
                    t
                }
            };
            let result = match step {
                Step::Upscale { scale } => {
                    stage(lf!("IA: aumentando resolución ({n}/{total})…", "AI: upscaling ({n}/{total})…"));
                    let (sw, sh) = ((w * scale).to_string(), (h * scale).to_string());
                    let s = scale.to_string();
                    match e.upscaler.as_str() {
                        "realesrgan" => video2x(&cur, &next, &["-p", "realesrgan", "--realesrgan-model", "realesrgan-plus"], &["-s", &s]).await,
                        "realcugan" => video2x(&cur, &next, &["-p", "realcugan", "--realcugan-model", "models-se"], &["-s", &s]).await,
                        _ => video2x(&cur, &next, &["-p", "libplacebo", "--libplacebo-shader", "anime4k-v4-a+a"], &["-w", &sw, "-h", &sh]).await,
                    }
                }
                Step::Interpolate { mul } => {
                    stage(lf!("IA: generando cuadros ({n}/{total})…", "AI: creating frames ({n}/{total})…"));
                    let model = if e.anime { "rife-anime" } else { "rife-v4.6" };
                    video2x(&cur, &next, &["-p", "rife", "--rife-model", model], &["-m", &mul.to_string()]).await
                }
                Step::Finish { height, fps } => {
                    stage(lf!("Ajustando tamaño y FPS ({n}/{total})…", "Adjusting size and FPS ({n}/{total})…"));
                    finish(&ffmpeg, &cur, path, &next, *height, *fps).await
                }
            };
            if let Err(err) = result {
                for t in &temps {
                    let _ = std::fs::remove_file(t);
                }
                let _ = std::fs::remove_file(&out);
                return Err(err);
            }
            cur = next;
        }
        for t in &temps {
            let _ = std::fs::remove_file(t);
        }
        let _ = std::fs::remove_file(path);
        Ok(out)
    }

    /// The ncnn processors crash on exit on some multi-GPU machines after
    /// finishing, so success is the log line plus a non-empty output.
    async fn video2x(input: &Path, output: &Path, proc_args: &[&str], extra: &[&str]) -> Result<(), String> {
        let mut cmd = Command::new(exe());
        cmd.arg("-i").arg(input).arg("-o").arg(output);
        cmd.args(proc_args).args(extra);
        cmd.args(["-c", "libx264", "-e", "crf=16", "-e", "preset=medium", "--no-progress", "--log-level", "info"]);
        cmd.kill_on_drop(true);
        crate::platform::prepare(&mut cmd);
        let out = cmd.output().await.map_err(|e| lf!("No se pudo iniciar Video2X: {e}", "Could not start Video2X: {e}"))?;
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let ok = log.contains("processed successfully")
            && std::fs::metadata(output).is_ok_and(|m| m.len() > 0);
        if ok {
            Ok(())
        } else {
            let last = log.lines().rev().find(|l| l.contains("[error]") || l.contains("[critical]"));
            Err(lf!("La IA no pudo procesar el video{}", "AI could not process the video{}", last.map(|l| format!(": {l}")).unwrap_or_default()))
        }
    }

    /// Exact height and frame rate; audio and subtitles come from the
    /// original download, untouched.
    async fn finish(
        ffmpeg: &Path,
        video: &Path,
        original: &Path,
        output: &Path,
        height: Option<u32>,
        fps: Option<u32>,
    ) -> Result<(), String> {
        let mut filters = Vec::new();
        if let Some(h) = height {
            filters.push(format!("scale=-2:{h}:flags=lanczos"));
        }
        if let Some(f) = fps {
            filters.push(format!("fps={f}"));
        }
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(video);
        cmd.arg("-i").arg(original);
        cmd.args(["-map", "0:v:0", "-map", "1:a?", "-c:a", "copy"]);
        if !filters.is_empty() {
            cmd.args(["-vf", &filters.join(",")]);
        }
        cmd.args(["-c:v", "libx264", "-crf", "16", "-preset", "medium", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]);
        cmd.arg(output).kill_on_drop(true);
        crate::platform::prepare(&mut cmd);
        let out = cmd.output().await.map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("FFmpeg: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or(tl!("falló", "failed"))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(h: Option<u32>, f: Option<u32>) -> Enhance {
        Enhance { height: h, fps: f, ..Default::default() }
    }

    #[test]
    fn nothing_to_do_when_the_video_already_fits() {
        assert!(plan(2160, 60.0, &e(Some(1440), None)).is_empty(), "never downscale with AI");
        assert!(plan(1080, 60.0, &e(None, Some(60))).is_empty());
        assert!(plan(1080, 59.94, &e(None, Some(60))).is_empty(), "59.94 counts as 60");
    }

    #[test]
    fn upscale_and_interpolate_steps() {
        assert_eq!(
            plan(1080, 60.0, &e(Some(2160), Some(144))),
            vec![
                Step::Upscale { scale: 2 },
                Step::Interpolate { mul: 3 },
                Step::Finish { height: Some(2160), fps: Some(144) },
            ]
        );
        assert_eq!(plan(240, 15.0, &e(Some(2160), None))[0], Step::Upscale { scale: 4 }, "capped at x4");
    }

    #[test]
    fn lower_fps_needs_no_ai() {
        assert_eq!(plan(1080, 60.0, &e(None, Some(25))), vec![Step::Finish { height: None, fps: Some(25) }]);
    }

    #[test]
    fn doubling_frames_follows_the_video() {
        let d = Enhance { fps_mul: Some(2), ..Default::default() };
        assert_eq!(plan(720, 15.0, &d), vec![Step::Interpolate { mul: 2 }, Step::Finish { height: None, fps: Some(30) }]);
        assert_eq!(plan(720, 29.97, &d), vec![Step::Interpolate { mul: 2 }, Step::Finish { height: None, fps: Some(60) }]);
        assert_eq!(label(&d), "x2 FPS");
    }

    #[test]
    fn labels_and_banner() {
        assert_eq!(label(&e(Some(2160), Some(120))), "4K 120 FPS");
        assert_eq!(label(&e(Some(1440), None)), "1440p");
        let b = "  Stream #0:0[0x1](und): Video: h264 (Main), yuv420p(tv, progressive), 320x240 [SAR 1:1 DAR 4:3], 134 kb/s, 15 fps, 15 tbr";
        assert_eq!(parse_banner(b), Some((320, 240, 15.0)));
        assert_eq!(parse_banner("no video"), None);
    }
}
