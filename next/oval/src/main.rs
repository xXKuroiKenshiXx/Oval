//! Oval Next: the native Rust desktop app. The download engine is shared with
//! the Tauri app (files in ../../src, compiled against the `tauri` host shim).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// ---- Shared engine (edit in ../../src) ----
#[macro_use]
#[path = "../../../src/i18n.rs"]
mod i18n;
#[path = "../../../src/bridge.rs"]
mod bridge;
#[path = "../../../src/channel.rs"]
mod channel;
#[path = "../../../src/editor_link.rs"]
mod editor_link;
#[path = "../../../src/downloads.rs"]
mod downloads;
#[path = "../../../src/enhance.rs"]
mod enhance;
#[path = "../../../src/sniff.rs"]
mod sniff;
#[path = "../../../src/social.rs"]
mod social;
#[path = "../../../src/engine.rs"]
mod engine;
#[path = "../../../src/extras.rs"]
mod extras;
#[path = "../../../src/live.rs"]
mod live;
#[path = "../../../src/platform.rs"]
mod platform;
#[path = "../../../src/settings.rs"]
mod settings;
#[path = "../../../src/tools.rs"]
mod tools;
#[path = "../../../src/tracks.rs"]
mod tracks;
#[path = "../../../src/transcript.rs"]
mod transcript;

// ---- Native app ----
mod app;
mod instance;
mod logic;
mod selftest;
mod sound;
mod thumbs;
mod update;
mod window;

slint::include_modules!();

use tauri::{AppHandle, Manager};

/// A native folder picker; `None` if dismissed. Used by the engine's bridge.
pub(crate) async fn pick_folder(
    _app: &AppHandle,
    title: &str,
    start: Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    let mut d = rfd::AsyncFileDialog::new().set_title(title);
    if let Some(s) = start.filter(|p| p.is_dir()) {
        d = d.set_directory(s);
    }
    d.pick_folder().await.map(|f| f.path().to_path_buf())
}

/// Sets up managed state exactly like the Tauri app's `setup`.
pub(crate) fn host() -> AppHandle {
    let app = AppHandle::new();
    app.manage(downloads::Queue::default());
    let s = settings::load(&app);
    i18n::apply(&s.language);
    app.manage(settings::Store(std::sync::Mutex::new(s)));
    app
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--selftest") {
        let code = selftest::run(&args[pos + 1..]);
        std::process::exit(code);
    }
    if args.iter().any(|a| a == "--version") {
        println!("Oval X {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // The same update Settings offers, for scripts and headless machines.
    if args.iter().any(|a| a == "--update") {
        std::process::exit(match tauri::async_runtime::block_on(update::run_cli()) {
            Ok(message) => {
                println!("{message}");
                0
            }
            Err(e) => {
                eprintln!("Oval: {e}");
                1
            }
        });
    }
    // One Oval at a time: a second start (or an oval:// link) wakes the first.
    let Some(guard) = instance::acquire(&args) else {
        return;
    };
    if let Err(e) = app::run(guard) {
        eprintln!("Oval: {e}");
        std::process::exit(1);
    }
}
