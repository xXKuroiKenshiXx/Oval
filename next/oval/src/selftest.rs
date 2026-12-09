//! Headless end-to-end check of the shared engine under the native host:
//! `oval --selftest [--audio] [--quality Q] [--parallel N] [--cancel-after S] URL...`
//! Prints one line per state change and `SELFTEST ok|fail ...` at the end.

use std::time::{Duration, Instant};

use tauri::{async_runtime, Manager};

use crate::downloads::{Mode, NewJob, Queue, Status};
use crate::{downloads, settings};

pub fn run(args: &[String]) -> i32 {
    let mut mode = Mode::Video;
    let mut quality: Option<String> = None;
    let mut parallel: Option<u32> = None;
    let mut cancel_after: Option<f64> = None;
    let mut folder: Option<String> = None;
    let mut enhance = crate::enhance::Enhance::default();
    let mut urls = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--audio" => mode = Mode::Audio,
            "--quality" => quality = it.next().cloned(),
            "--parallel" => parallel = it.next().and_then(|v| v.parse().ok()),
            "--cancel-after" => cancel_after = it.next().and_then(|v| v.parse().ok()),
            "--folder" => folder = it.next().cloned(),
            "--upscale" => enhance.height = it.next().and_then(|v| v.parse().ok()),
            "--fps" => enhance.fps = it.next().and_then(|v| v.parse().ok()),
            "--anime" => enhance.anime = true,
            u => urls.push(u.to_string()),
        }
    }
    if urls.is_empty() {
        eprintln!("usage: oval --selftest [--audio] [--quality Q] [--parallel N] [--cancel-after S] [--folder DIR] URL...");
        return 2;
    }

    let app = crate::host();
    app.on_event(|event, v| {
        if event == "engine" {
            println!("engine {}", v);
        }
    });
    // In memory only: a self-test never rewrites the user's settings.json.
    if let Some(n) = parallel {
        app.state::<settings::Store>().0.lock().unwrap().concurrency = n.clamp(1, 8);
    }
    let t0 = Instant::now();
    async_runtime::block_on(async {
        crate::engine::prepare(&app).await.map_err(|e| {
            println!("SELFTEST fail engine: {e}");
        })
    })
    .ok();
    println!("engine_ready_ms {}", t0.elapsed().as_millis());

    let items = urls
        .iter()
        .map(|u| NewJob {
            url: u.clone(),
            // Absolute folder, so tests never write into the user's downloads.
            dir: folder.as_ref().map(std::path::PathBuf::from),
            enhance: (enhance.height.is_some() || enhance.fps.is_some()).then(|| enhance.clone()),
            ..NewJob::default()
        })
        .collect();
    let queue = app.state::<Queue>();
    let jobs = queue.add(&app, items, mode, quality.as_deref(), None, false);
    let ids: Vec<u64> = jobs.iter().map(|j| j.id).collect();
    let t1 = Instant::now();
    let mut last = String::new();
    let mut cancelled = false;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let list: Vec<_> = queue.list().into_iter().filter(|j| ids.contains(&j.id)).collect();
        let line = list
            .iter()
            .map(|j| format!("#{} {:?} {:.0}% {:.1}MB/s {}", j.id, j.status, j.progress * 100.0, j.speed / 1e6, j.stage.clone().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(" | ");
        if line != last {
            println!("{:>6.1}s {line}", t1.elapsed().as_secs_f64());
            last = line;
        }
        if let (Some(s), false) = (cancel_after, cancelled) {
            if t1.elapsed().as_secs_f64() >= s {
                for id in &ids {
                    queue.cancel(&app, *id);
                }
                cancelled = true;
                std::thread::sleep(Duration::from_secs(2));
                let left = queue.list().into_iter().filter(|j| ids.contains(&j.id)).count();
                let orphans = count_engines();
                println!("SELFTEST {} cancel: jobs_left={left} ytdlp_processes={orphans}",
                    if left == 0 && orphans == 0 { "ok" } else { "fail" });
                return if left == 0 && orphans == 0 { 0 } else { 1 };
            }
        }
        if list.iter().all(|j| matches!(j.status, Status::Done | Status::Error)) {
            let ok = list.iter().all(|j| j.status == Status::Done);
            for j in &list {
                let size = j.path.as_deref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
                println!("result #{} {:?} {} bytes={} err={}", j.id, j.status, j.path.clone().unwrap_or_default(), size, j.error.clone().unwrap_or_default());
            }
            println!("SELFTEST {} total_s={:.1} root={}", if ok { "ok" } else { "fail" },
                t1.elapsed().as_secs_f64(), downloads::download_root(&app).display());
            return if ok { 0 } else { 1 };
        }
    }
}

/// yt-dlp processes started by this Oval (children of this process).
fn count_engines() -> usize {
    #[cfg(windows)]
    {
        let me = std::process::id();
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &format!(
                "@(Get-CimInstance Win32_Process -Filter 'ParentProcessId={me}' | Where-Object Name -match 'yt-dlp|ffmpeg').Count"
            )])
            .output();
        out.ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
            .unwrap_or(0)
    }
    #[cfg(not(windows))]
    {
        let me = std::process::id().to_string();
        std::process::Command::new("pgrep").args(["-P", &me, "-f", "yt-dlp|ffmpeg"]).output()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().count()).unwrap_or(0)
    }
}
