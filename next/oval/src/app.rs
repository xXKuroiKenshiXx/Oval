//! The native UI controller: the Rust port of ui/app.js. It owns the UI state
//! on the UI thread, turns engine events into view rows, and calls the shared
//! engine for every user action. Heavy work runs on the tokio runtime and comes
//! back with `slint::invoke_from_event_loop`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use tauri::{async_runtime, AppHandle, Manager};

use crate::downloads::{self, Mode, NewJob, Queue};
use crate::{logic, settings, thumbs, window};
use crate::{AppWindow, JobView, MenuItem, Section, TileRow, TileView};

// ------------------------------------------------------------------ prefs

/// What app.js kept in localStorage, now a small JSON next to settings.json.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    tab: String,
    mode: String,
    q_video: String,
    q_audio: String,
    q_live: String,
    /// Target frame rate ("" = the video's own).
    q_fps: String,
    /// Data saver: the lowest bitrate at the chosen resolution.
    saver: bool,
    /// The optional AI pack was offered once already.
    ai_offered: bool,
    size: Option<(f32, f32)>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            tab: "link".into(),
            mode: "video".into(),
            q_video: String::new(),
            q_audio: String::new(),
            q_live: String::new(),
            q_fps: String::new(),
            saver: false,
            ai_offered: false,
            size: None,
        }
    }
}

fn prefs_file() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("OVAL_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join("ui.json"));
    }
    Some(dirs::config_dir()?.join("Oval").join("ui.json"))
}

fn load_prefs() -> Prefs {
    prefs_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

/// Written to a temp file and renamed, so a crash never leaves half a file.
fn save_prefs(p: &Prefs) {
    let Some(f) = prefs_file() else { return };
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = f.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(p).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
}

// ------------------------------------------------------------------ data

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct JobData {
    id: u64,
    title: String,
    thumbnail: Option<String>,
    status: String,
    mode: String,
    progress: f64,
    downloaded: f64,
    total: f64,
    speed: f64,
    eta: Option<f64>,
    error: Option<String>,
    path: Option<String>,
    live: bool,
    elapsed: f64,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct EngineState {
    ready: bool,
    message: String,
    progress: Option<f64>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Entry {
    id: String,
    url: String,
    title: String,
    duration: Option<f64>,
    thumbnail: Option<String>,
    #[serde(skip)]
    off: bool,
    #[serde(skip)]
    have: bool,
    #[serde(skip)]
    partial: bool,
}

#[derive(Default)]
struct Disk {
    ids: HashSet<String>,
    partial: HashSet<String>,
    exact: HashSet<String>,
    long: Vec<String>,
}

#[derive(Default)]
struct Channel {
    token: u64,
    entries: Vec<Entry>,
    shown: Vec<usize>,
    name: Option<String>,
    last: Option<usize>,
    loading: bool,
    query: String,
    disk: Option<Disk>,
    disk_asked: bool,
    scroll: (f32, f32),
}

#[derive(Default)]
struct Tracks {
    url: String,
    list: Vec<crate::tracks::AudioTrack>,
    lang: String,
    ticket: u64,
    /// Best height and frame rate of the probed link.
    height: Option<u32>,
    fps: Option<f64>,
    /// Bitrates and duration, for the size estimate.
    info: Option<crate::tracks::Info>,
}

struct Ctl {
    app: AppHandle,
    ui: slint::Weak<AppWindow>,
    prefs: Prefs,
    jobs: BTreeMap<u64, JobData>,
    link_model: Rc<VecModel<JobView>>,
    live_model: Rc<VecModel<JobView>>,
    rows: Rc<VecModel<TileRow>>,
    engine: EngineState,
    channel: Channel,
    tracks: Tracks,
    menu_ctx: String,
    /// What the round popup is showing: "settings", "ai-offer", "notice".
    sheet_ctx: String,
    /// The newer release found at launch.
    release: Option<crate::update::Release>,
    /// The link waiting for the AI notice to be answered.
    pending: Option<String>,
    last_clip: String,
    toast: Timer,
    track_timer: Timer,
}

thread_local! {
    static CTL: RefCell<Option<Ctl>> = const { RefCell::new(None) };
}

/// Runs `f` with the controller. Re-entrant calls are deferred one tick.
fn with<R: 'static>(f: impl FnOnce(&mut Ctl) -> R + 'static) {
    let busy = CTL.with(|c| c.try_borrow_mut().is_err());
    if busy {
        Timer::single_shot(Duration::ZERO, move || with(f));
        return;
    }
    CTL.with(|c| {
        if let Some(ctl) = c.borrow_mut().as_mut() {
            f(ctl);
        }
    });
}

/// Like `with`, from any thread.
fn later(f: impl FnOnce(&mut Ctl) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with(f));
}

// ------------------------------------------------------------------ quality

const FPS: &[&str] = &["", "10", "24", "25", "30", "50", "60", "120", "144", "240"];

fn ai_offer() -> &'static str {
    tl!(
        "A veces un video no llega a la resolución o los FPS que elegís. Con los mejoradores IA (Real-ESRGAN y RIFE, gratuitos y de código abierto), Oval descarga la mejor versión disponible y la lleva hasta lo que pediste. Son opcionales y se instalan una sola vez.",
        "Some videos do not reach the resolution or FPS you choose. With the AI enhancers (Real-ESRGAN and RIFE, free and open source), Oval downloads the best version there is and takes it up to what you asked for. They are optional and install only once."
    )
}

/// The English name of the options kept in the constant lists.
fn qtext(s: &'static str) -> &'static str {
    match s {
        "Máxima" => tl!("Máxima", "Best"),
        "Máx" => tl!("Máx", "Best"),
        _ => s,
    }
}

fn upscaler_note(key: &str, es: &'static str) -> &'static str {
    match key {
        "anime4k" => tl!(es, "fast, sharp and clean"),
        "realesrgan" => tl!(es, "photographic detail, slow"),
        _ => tl!(es, "alternative AI model"),
    }
}

/// Oval's own settings folder (or the test one).
fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("OVAL_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    let d = dirs::config_dir()?.join("Oval");
    let _ = std::fs::create_dir_all(&d);
    Some(d)
}

const Q_VIDEO: &[(&str, &str, &str)] = &[
    ("", "Original", "Original"),
    ("2160", "4K", "4K"),
    ("1440", "1440p", "1440p"),
    ("1080", "1080p", "1080p"),
    ("720", "720p", "720p"),
    ("480", "480p", "480p"),
    ("360", "360p", "360p"),
];
const Q_AUDIO: &[(&str, &str, &str)] = &[
    ("", "Máxima", "Máx"),
    ("320", "320 kbps", "320k"),
    ("192", "192 kbps", "192k"),
    ("128", "128 kbps", "128k"),
];
const Q_LIVE: &[(&str, &str, &str)] = &[
    ("", "Máxima", "Máx"),
    ("1080", "1080p", "1080p"),
    ("720", "720p", "720p"),
    ("480", "480p", "480p"),
    ("360", "360p", "360p"),
];

impl Ctl {
    fn ui(&self) -> Option<AppWindow> {
        self.ui.upgrade()
    }

    fn mode(&self) -> Mode {
        if self.prefs.mode == "audio" {
            Mode::Audio
        } else {
            Mode::Video
        }
    }

    fn qkey(&self, ctx: &str) -> &'static str {
        if ctx == "live" {
            "live"
        } else if self.prefs.mode == "audio" {
            "audio"
        } else {
            "video"
        }
    }

    fn qlist(key: &str) -> &'static [(&'static str, &'static str, &'static str)] {
        match key {
            "audio" => Q_AUDIO,
            "live" => Q_LIVE,
            _ => Q_VIDEO,
        }
    }

    fn qvalue(&self, key: &str) -> &str {
        match key {
            "audio" => &self.prefs.q_audio,
            "live" => &self.prefs.q_live,
            _ => &self.prefs.q_video,
        }
    }

    fn quality(&self, ctx: &str) -> Option<String> {
        let key = self.qkey(ctx);
        let v = self.qvalue(key);
        let v = if v == "light" { "720" } else { v };
        // Data saver needs a height: the chosen one or the video's best.
        if key == "video" && self.prefs.saver {
            let h = if v.is_empty() { self.tracks.height.map(|h| h.to_string()).unwrap_or_default() } else { v.to_string() };
            if !h.is_empty() {
                return Some(format!("{h}s"));
            }
        }
        (!v.is_empty()).then(|| v.to_string())
    }

    fn render_quality(&self) {
        let Some(ui) = self.ui() else { return };
        let label = |key: &str| {
            let v = self.qvalue(key);
            let list = Self::qlist(key);
            qtext(list.iter().find(|q| q.0 == v).unwrap_or(&list[0]).2).to_string()
        };
        let m = self.qkey("link");
        ui.set_q_link(label(m).into());
        ui.set_q_channel(label(m).into());
        ui.set_q_live(label("live").into());
        ui.set_q_fps(match self.prefs.q_fps.as_str() {
            "" => "FPS".into(),
            v if v.starts_with('x') => format!("FPS {v}").into(),
            v => format!("{v} FPS").into(),
        });
        let est = if self.prefs.mode == "video" {
            self.tracks.info.as_ref().and_then(|i| {
                let h = self.prefs.q_video.parse::<u32>().ok().filter(|h| self.tracks.height.is_none_or(|vh| *h <= vh));
                i.estimate(h, self.prefs.saver)
            })
        } else {
            None
        };
        ui.set_size_hint(est.map(|b| lf!("Peso aproximado: {}", "Approximate size: {}", crate::tracks::human_size(b))).unwrap_or_default().into());
        let s = settings::get(&self.app);
        ui.set_q_format(if self.prefs.mode == "audio" { s.audio_format } else { s.container }.to_uppercase().into());
        ui.set_mode(self.prefs.mode.clone().into());
    }

    fn render_tracks(&self) {
        let Some(ui) = self.ui() else { return };
        ui.set_show_track(self.tracks.list.len() >= 2);
        let label = self
            .tracks
            .list
            .iter()
            .find(|t| t.lang == self.tracks.lang)
            .map(|t| t.lang.split('-').next().unwrap_or("").to_uppercase())
            .unwrap_or_else(|| "Auto".into());
        ui.set_q_track(label.into());
    }

    // ---------------------------------------------------------- toast

    fn toast(&mut self, text: impl Into<String>, bad: bool) {
        let Some(ui) = self.ui() else { return };
        ui.set_toast_text(text.into().into());
        ui.set_toast_bad(bad);
        ui.set_toast_show(true);
        let weak = self.ui.clone();
        self.toast.start(TimerMode::SingleShot, Duration::from_millis(2600), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast_show(false);
            }
        });
    }

    fn shake(&self, which: &str) {
        let Some(ui) = self.ui() else { return };
        match which {
            "link" => ui.set_shake_link(ui.get_shake_link() + 1),
            "channel" => ui.set_shake_channel(ui.get_shake_channel() + 1),
            _ => ui.set_shake_live(ui.get_shake_live() + 1),
        }
    }

    // ---------------------------------------------------------- tabs

    fn set_tab(&mut self, tab: &str) {
        let tab = if ["link", "channel", "live"].contains(&tab) { tab } else { "link" };
        self.prefs.tab = tab.into();
        save_prefs(&self.prefs);
        if let Some(ui) = self.ui() {
            ui.set_tab(tab.into());
            ui.set_menu_open(false);
            let weak = self.ui.clone();
            Timer::single_shot(Duration::from_millis(60), move || {
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_focus_tab_input();
                }
            });
        }
    }

    fn set_mode(&mut self, mode: &str) {
        self.prefs.mode = if mode == "audio" { "audio" } else { "video" }.into();
        save_prefs(&self.prefs);
        self.render_quality();
    }

    // ---------------------------------------------------------- queue

    fn meta(&self, j: &JobData) -> (bool, String, String, String) {
        let join = |parts: Vec<String>| {
            parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
        };
        let tail = |s: String| if s.is_empty() { s } else { format!(" · {s}") };
        if j.status == "starting" && !self.engine.ready {
            let p = self
                .engine
                .progress
                .map(|p| format!(" · {}%", (p * 100.0).round()))
                .unwrap_or_default();
            return (false, String::new(), format!("{}{p}", self.engine.message), String::new());
        }
        if j.live {
            return match j.status.as_str() {
                "queued" | "starting" => (false, "".into(), tl!("Conectando al directo…", "Connecting to the stream…").into(), "".into()),
                "downloading" => (
                    true,
                    logic::stamp(j.elapsed),
                    tail(join(vec![
                        logic::bytes(j.downloaded),
                        if j.speed > 0.0 { logic::mbps(j.speed) } else { String::new() },
                    ])),
                    "".into(),
                ),
                "processing" => (false, "".into(), tl!("Guardando la grabación…", "Saving the recording…").into(), "".into()),
                "done" => (
                    false,
                    "Guardado".into(),
                    tail(join(vec![
                        if j.elapsed > 0.0 { logic::stamp(j.elapsed) } else { String::new() },
                        logic::bytes(j.total),
                        tl!("clic para mostrar", "click to show").into(),
                    ])),
                    "".into(),
                ),
                _ => (false, "".into(), j.error.clone().unwrap_or_else(|| "Error".into()), "".into()),
            };
        }
        let pct = format!("{}%", (j.progress * 100.0).floor() as i64);
        let size = if j.total > 0.0 {
            format!("{} de {}", logic::bytes(j.downloaded), logic::bytes(j.total))
        } else {
            logic::bytes(j.downloaded)
        };
        match j.status.as_str() {
            "queued" => (false, "".into(), tl!("En cola", "Queued").into(), "".into()),
            "starting" => (false, "".into(), tl!("Conectando…", "Connecting…").into(), "".into()),
            "downloading" => {
                let speed = if j.speed > 0.0 { format!("{}/s", logic::bytes(j.speed)) } else { String::new() };
                let mut rest = tail(join(vec![size, speed]));
                let eta = j.eta.map(|e| format!("quedan {}", logic::clock(Some(e)))).unwrap_or_default();
                if !eta.is_empty() {
                    rest.push_str(" · ");
                }
                (false, pct, rest, eta)
            }
            "processing" => (
                false,
                "".into(),
                if j.mode == "audio" { tl!("Convirtiendo a MP3…", "Converting to MP3…") } else { tl!("Uniendo vídeo y audio…", "Merging video and audio…") }.into(),
                "".into(),
            ),
            "paused" => (false, "".into(), join(vec![tl!("En pausa", "Paused").into(), pct, size]), "".into()),
            "done" => (
                false,
                "Listo".into(),
                tail(join(vec![logic::bytes(j.total), tl!("clic para mostrar", "click to show").into()])),
                "".into(),
            ),
            _ => (false, "".into(), j.error.clone().unwrap_or_else(|| "Error".into()), "".into()),
        }
    }

    fn view(&self, j: &JobData) -> JobView {
        let (rec, lead, rest, eta) = self.meta(j);
        let icon = if j.status == "error" {
            "retry"
        } else if j.live {
            "stop"
        } else if j.status == "paused" {
            "play"
        } else {
            "pause"
        };
        let toggle_title = match icon {
            "retry" => "Reintentar",
            "play" => "Reanudar",
            "stop" => tl!("Detener y guardar", "Stop and save"),
            _ => "Pausar",
        };
        let stop_title = if j.status == "done" {
            tl!("Quitar de la lista", "Remove from list")
        } else if j.live {
            tl!("Descartar grabación", "Discard recording")
        } else {
            tl!("Cancelar", "Cancel")
        };
        let thumb = j.thumbnail.as_deref().filter(|t| !t.is_empty());
        let img = thumb.and_then(thumbs::get);
        if let (Some(t), None) = (thumb, &img) {
            thumbs::request(t, |_| with(|c| c.render_all_jobs()));
        }
        JobView {
            id: j.id as i32,
            title: j.title.clone().into(),
            status: j.status.clone().into(),
            progress: j.progress as f32,
            has_thumb: img.is_some(),
            thumb: img.unwrap_or_default(),
            live: j.live,
            rec,
            lead: lead.into(),
            rest: rest.into(),
            eta: eta.into(),
            icon: icon.into(),
            toggle_title: toggle_title.into(),
            stop_title: stop_title.into(),
        }
    }

    fn model_for(&self, live: bool) -> &Rc<VecModel<JobView>> {
        if live {
            &self.live_model
        } else {
            &self.link_model
        }
    }

    /// Updates one row in place (keeps its animation state) or appends it.
    fn render_job(&self, id: u64) {
        let Some(j) = self.jobs.get(&id) else { return };
        let v = self.view(j);
        let m = self.model_for(j.live);
        match (0..m.row_count()).find(|&i| m.row_data(i).map(|r| r.id) == Some(id as i32)) {
            Some(i) => m.set_row_data(i, v),
            None => m.push(v),
        }
        self.sync_chrome();
    }

    fn render_all_jobs(&self) {
        let ids: Vec<u64> = self.jobs.keys().copied().collect();
        for id in ids {
            self.render_job(id);
        }
    }

    fn remove_job(&mut self, id: u64) {
        let Some(j) = self.jobs.remove(&id) else { return };
        let m = self.model_for(j.live);
        if let Some(i) = (0..m.row_count()).find(|&i| m.row_data(i).map(|r| r.id) == Some(id as i32)) {
            m.remove(i);
        }
        self.sync_chrome();
    }

    fn sync_chrome(&self) {
        if let Some(ui) = self.ui() {
            ui.set_has_done(self.jobs.values().any(|j| j.status == "done"));
        }
    }

    // ---------------------------------------------------------- engine events

    fn on_event(&mut self, event: &str, v: Value) {
        match event {
            "job" => {
                let Ok(j) = serde_json::from_value::<JobData>(v) else { return };
                let was = self.jobs.get(&j.id).map(|p| p.status.clone());
                let done_now = j.status == "done" && was.as_deref().is_some_and(|w| w != "done");
                let id = j.id;
                self.jobs.insert(id, j);
                self.render_job(id);
                if done_now {
                    self.refresh_disk_soon();
                    self.save_history();
                    self.sound(crate::sound::Sound::Done);
                }
            }
            "job-removed" => {
                if let Some(id) = v.as_u64() {
                    self.remove_job(id);
                    self.save_history();
                }
            }
            "engine" => {
                if let Ok(e) = serde_json::from_value::<EngineState>(v) {
                    self.engine = e;
                    self.render_engine();
                }
            }
            "channel-batch" => self.on_batch(v),
            "channel-details" => self.on_details(v),
            _ => {}
        }
    }

    fn render_engine(&self) {
        if let Some(ui) = self.ui() {
            ui.set_engine_ready(self.engine.ready);
            let pct = self
                .engine
                .progress
                .map(|p| format!(" {}%", (p * 100.0).round()))
                .unwrap_or_default();
            ui.set_engine_message(format!("{}{pct}", self.engine.message).into());
            ui.set_engine_progress(self.engine.progress.map(|p| p as f32).unwrap_or(-1.0));
        }
        let starting: Vec<u64> =
            self.jobs.values().filter(|j| j.status == "starting").map(|j| j.id).collect();
        for id in starting {
            self.render_job(id);
        }
    }

    // ---------------------------------------------------------- links

    /// Asks first when the choice needs AI on this link (the notice the
    /// user sees every time), otherwise downloads right away.
    fn add_links(&mut self, text: &str) -> bool {
        let urls = logic::extract_urls(text);
        if urls.len() == 1
            && urls[0] == self.tracks.url
            && !logic::is_collection(&urls[0])
            && !logic::is_live(&urls[0])
        {
            if let Some(msg) = self.needs_ai("link") {
                self.pending = Some(text.to_string());
                self.show_notice(msg);
                return true;
            }
        }
        self.add_links_now(text, crate::enhance::ai_installed())
    }

    fn add_links_now(&mut self, text: &str, use_ai: bool) -> bool {
        if use_ai && !crate::enhance::ai_installed() {
            // Accepted in the notice: install first, then download.
            let text = text.to_string();
            let app = self.app.clone();
            self.toast(tl!("Instalando mejoradores IA…", "Installing AI enhancers…"), false);
            async_runtime::spawn(async move {
                let r = crate::enhance::install_ai(&app).await;
                later(move |c| match r {
                    Ok(()) => {
                        c.add_links_now(&text, true);
                    }
                    Err(e) => c.toast(e, true),
                });
            });
            return true;
        }
        let urls = logic::extract_urls(text);
        if urls.is_empty() {
            self.shake("link");
            self.toast(tl!("Eso no parece un enlace", "That does not look like a link"), true);
            return false;
        }
        if urls.len() == 1 && logic::is_collection(&urls[0]) {
            self.set_tab("channel");
            if let Some(ui) = self.ui() {
                ui.set_channel_text(urls[0].clone().into());
            }
            self.load_channel();
            return true;
        }
        if urls.len() == 1 && logic::is_live(&urls[0]) {
            self.set_tab("live");
            self.start_recording(&urls[0]);
            self.toast(tl!("Es un directo: grabando", "It is a live stream: recording"), false);
            return true;
        }
        let single = urls.len() == 1;
        for url in &urls {
            if logic::is_live(url) {
                self.start_recording(url);
            } else {
                let audio = (single && self.tracks.url == *url && !self.tracks.lang.is_empty())
                    .then(|| self.tracks.lang.clone());
                let enhance = if use_ai { self.enhance() } else { self.enhance_without_ai() };
                let item = NewJob { url: url.clone(), audio, enhance, ..NewJob::default() };
                let q = self.quality("link");
                self.app.state::<Queue>().add(&self.app, vec![item], self.mode(), q.as_deref(), None, false);
            }
        }
        if urls.len() > 1 {
            self.toast(lf!("{} descargas en cola", "{} downloads queued", urls.len()), false);
        }
        true
    }

    fn start_recording(&mut self, url: &str) {
        if logic::host_of(url) == "kick.com" && !logic::is_live(url) {
            self.set_tab("link");
            let q = self.quality("link");
            let item = NewJob { url: url.into(), ..NewJob::default() };
            self.app.state::<Queue>().add(&self.app, vec![item], self.mode(), q.as_deref(), None, false);
            return;
        }
        let q = self.quality("live");
        let item = NewJob { url: url.into(), ..NewJob::default() };
        self.app.state::<Queue>().add(&self.app, vec![item], Mode::Video, q.as_deref(), None, true);
    }

    fn probe_tracks(&mut self, text: &str) {
        self.track_timer.stop();
        let urls = logic::extract_urls(text);
        let url = if urls.len() == 1 && !logic::is_collection(&urls[0]) && !logic::is_live(&urls[0]) {
            urls[0].clone()
        } else {
            String::new()
        };
        if url == self.tracks.url {
            return;
        }
        self.tracks = Tracks { url: url.clone(), ticket: self.tracks.ticket + 1, ..Tracks::default() };
        self.render_tracks();
        if url.is_empty() {
            return;
        }
        let ticket = self.tracks.ticket;
        let app = self.app.clone();
        self.track_timer.start(TimerMode::SingleShot, Duration::from_millis(500), move || {
            let app = app.clone();
            let url = url.clone();
            async_runtime::spawn(async move {
                if let Ok(info) = crate::tracks::inspect(&app, &url).await {
                    later(move |c| {
                        if c.tracks.ticket == ticket {
                            c.tracks.list = info.tracks.clone();
                            c.tracks.height = info.height;
                            c.tracks.fps = info.fps;
                            c.tracks.info = Some(info);
                            c.render_tracks();
                            c.render_quality();
                        }
                    });
                }
            });
        });
    }

    // ---------------------------------------------------------- menu

    fn open_menu(&mut self, ctx: &str) {
        let Some(ui) = self.ui() else { return };
        if ui.get_menu_open() && self.menu_ctx == ctx {
            ui.set_menu_open(false);
            return;
        }
        self.menu_ctx = ctx.into();
        // Exact "IA" badges only where the video was probed (one link).
        let probed = ctx == "link" || ctx == "fps";
        let (vh, vfps) = if probed { (self.tracks.height, self.tracks.fps) } else { (None, None) };
        let items: Vec<MenuItem> = if ctx == "format" {
            let s = settings::get(&self.app);
            let audio = self.prefs.mode == "audio";
            ui.set_menu_title(if audio { tl!("FORMATO DE AUDIO", "AUDIO FORMAT") } else { tl!("FORMATO DE VIDEO", "VIDEO FORMAT") }.into());
            let (list, cur): (&[(&str, &str)], String) = if audio {
                (&[("mp3", tl!("compatible con todo", "plays everywhere")), ("m4a", tl!("AAC, buena calidad", "AAC, good quality")), ("opus", tl!("el más liviano", "smallest")), ("wav", tl!("sin comprimir", "uncompressed")), ("flac", tl!("sin pérdida", "lossless"))], s.audio_format)
            } else {
                (&[("mp4", tl!("compatible con todo", "plays everywhere")), ("mkv", tl!("guarda todas las pistas", "keeps every track")), ("webm", tl!("abierto, liviano", "open, small"))], s.container)
            };
            list.iter()
                .map(|(v, note)| MenuItem { value: (*v).into(), label: v.to_uppercase().into(), note: (*note).into(), on: *v == cur, ai: false })
                .collect()
        } else if ctx == "track" {
            ui.set_menu_title(tl!("PISTA DE AUDIO", "AUDIO TRACK").into());
            std::iter::once(MenuItem {
                value: "".into(),
                label: tl!("Automática", "Automatic").into(),
                note: tl!("la principal del video", "the video's main one").into(),
                on: self.tracks.lang.is_empty(),
                ai: false,
            })
            .chain(self.tracks.list.iter().map(|t| MenuItem {
                value: t.lang.clone().into(),
                label: t.label.clone().into(),
                note: if t.original { "original".into() } else { "".into() },
                on: t.lang == self.tracks.lang,
                ai: false,
            }))
            .collect()
        } else if ctx.starts_with("fps") {
            ui.set_menu_title(tl!("FOTOGRAMAS POR SEGUNDO", "FRAMES PER SECOND").into());
            let cur = self.prefs.q_fps.clone();
            // The AI can only multiply frames; any other number is a lower
            // rate, typed in the custom row (plain FFmpeg).
            let mut values: Vec<String> = vec!["".into(), "x2".into(), "x4".into()];
            if !cur.is_empty() && !values.contains(&cur) {
                values.push(cur.clone());
            }
            values
                .iter()
                .map(|v| {
                    let n: Option<f64> = v.parse().ok();
                    MenuItem {
                        value: v.clone().into(),
                        label: match v.as_str() {
                            "" => "Original".into(),
                            "x2" => tl!("Duplicar cuadros (x2)", "Double frames (x2)").into(),
                            "x4" => tl!("Cuadruplicar (x4)", "Quadruple (x4)").into(),
                            _ => format!("{v} FPS").into(),
                        },
                        note: match (v.as_str(), vfps) {
                            ("", Some(f)) => lf!("{} FPS del video", "{} FPS in the video", f.round()).into(),
                            ("", None) => tl!("los del video", "same as the video").into(),
                            ("x2" | "x4", Some(f)) => format!("{} FPS", (f * if v == "x2" { 2.0 } else { 4.0 }).round()).into(),
                            ("x2" | "x4", None) => tl!("movimiento más fluido", "smoother motion").into(),
                            _ => "".into(),
                        },
                        on: *v == cur,
                        ai: v.starts_with('x') || matches!((n, vfps), (Some(n), Some(f)) if n > f + 0.5),
                    }
                })
                .collect()
        } else {
            let key = self.qkey(ctx);
            ui.set_menu_title(if key == "audio" { tl!("CALIDAD DE AUDIO", "AUDIO QUALITY") } else { tl!("CALIDAD DE VIDEO", "VIDEO QUALITY") }.into());
            let cur = self.qvalue(key).to_string();
            let est = |v: &str| -> String {
                if key != "video" {
                    return String::new();
                }
                let Some(info) = &self.tracks.info else { return String::new() };
                let h = v.parse::<u32>().ok();
                if h.zip(vh).is_some_and(|(h, vh)| h > vh) {
                    return String::new();
                }
                info.estimate(h, self.prefs.saver).map(|b| format!("≈ {}", crate::tracks::human_size(b))).unwrap_or_default()
            };
            Self::qlist(key)
                .iter()
                .map(|(v, label, _)| MenuItem {
                    value: (*v).into(),
                    label: qtext(label).into(),
                    note: match *v {
                        "" => match vh {
                            Some(h) => [lf!("{h}p del video", "video is {h}p"), est(v)].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · "),
                            None => tl!("la mejor disponible", "best available").into(),
                        },
                        v => est(v),
                        _ => String::new(),
                    }
                    .into(),
                    on: *v == cur,
                    ai: key == "video"
                        && matches!((v.parse::<u32>().ok(), vh), (Some(want), Some(h)) if want > h),
                })
                .collect()
        };
        ui.set_menu_items(ModelRc::new(VecModel::from(items)));
        ui.set_show_bitrate(self.prefs.mode == "video" && matches!(ctx, "link" | "channel"));
        ui.set_saver(self.prefs.saver);
        ui.set_menu_ctx(ctx.into());
        ui.set_menu_open(true);
    }

    fn menu_pick(&mut self, value: &str) {
        self.sound(crate::sound::Sound::Tick);
        if self.menu_ctx == "format" {
            let v = value.to_string();
            if self.prefs.mode == "audio" {
                settings::update(&self.app, |s| s.audio_format = v);
            } else {
                settings::update(&self.app, |s| s.container = v);
            }
            self.render_quality();
        } else if self.menu_ctx == "track" {
            self.tracks.lang = value.into();
            self.render_tracks();
        } else if self.menu_ctx.starts_with("fps") {
            self.prefs.q_fps = value.into();
            save_prefs(&self.prefs);
            self.render_quality();
        } else if let Some(b) = value.strip_prefix("br:") {
            self.prefs.saver = b == "saver";
            save_prefs(&self.prefs);
            self.render_quality();
            let ctx = self.menu_ctx.clone();
            if let Some(ui) = self.ui() {
                ui.set_menu_open(false);
            }
            self.open_menu(&ctx);
            return;
        } else {
            let key = self.qkey(&self.menu_ctx.clone());
            match key {
                "audio" => self.prefs.q_audio = value.into(),
                "live" => self.prefs.q_live = value.into(),
                _ => self.prefs.q_video = value.into(),
            }
            save_prefs(&self.prefs);
            self.render_quality();
        }
        if let Some(ui) = self.ui() {
            ui.set_menu_open(false);
        }
    }

    fn fps_custom(&mut self, text: &str) {
        match text.trim().parse::<u32>() {
            Ok(n) if (1..=480).contains(&n) && !self.tracks.fps.is_some_and(|f| n as f64 >= f) => {
                self.prefs.q_fps = n.to_string();
                save_prefs(&self.prefs);
                self.render_quality();
                if let Some(ui) = self.ui() {
                    ui.set_menu_open(false);
                }
            }
            Ok(n) if self.tracks.fps.is_some_and(|f| n as f64 >= f) => {
                self.toast(lf!("Escribe menos de {} FPS: para más, usa Duplicar", "Type fewer than {} FPS: for more, use Double", self.tracks.fps.unwrap_or(0.0).round()), true)
            }
            _ => self.toast(tl!("Escribe un número entre 1 y 480", "Type a number between 1 and 480"), true),
        }
    }

    // ---------------------------------------------------------- AI

    /// What the AI step should aim for, from the chosen quality and FPS.
    fn enhance(&self) -> Option<crate::enhance::Enhance> {
        if self.prefs.mode == "audio" {
            return None;
        }
        let height = self.prefs.q_video.parse::<u32>().ok();
        let fps = self.prefs.q_fps.parse::<u32>().ok();
        let fps_mul = self.prefs.q_fps.strip_prefix('x').and_then(|m| m.parse::<u32>().ok());
        let s = settings::get(&self.app);
        (height.is_some() || fps.is_some() || fps_mul.is_some()).then(|| crate::enhance::Enhance {
            height,
            fps,
            fps_mul,
            anime: s.ai_anime,
            upscaler: s.ai_upscaler,
        })
    }

    /// The probed link needs AI for what was chosen (more pixels or frames
    /// than it has). Lowering FPS is plain FFmpeg, no AI.
    fn needs_ai(&self, ctx: &str) -> Option<String> {
        let e = self.enhance()?;
        let mut parts = Vec::new();
        if ctx == "link" {
            if let (Some(want), Some(h)) = (e.height, self.tracks.height) {
                if want > h {
                    parts.push((format!("{}", crate::enhance::label(&crate::enhance::Enhance { height: Some(want), ..Default::default() })), format!("{h}p")));
                }
            }
            if let Some(m) = e.fps_mul {
                parts.push((format!("x{m} FPS"), self.tracks.fps.map(|f| format!("{} FPS", f.round())).unwrap_or_default()));
            }
            if let (Some(want), Some(f)) = (e.fps, self.tracks.fps) {
                if want as f64 > f + 0.5 {
                    parts.push((format!("{want} FPS"), format!("{} FPS", f.round())));
                }
            }
        } else if e.height.is_some_and(|h| h >= 1440) || e.fps.is_some_and(|f| f > 60) || e.fps_mul.is_some() {
            parts.push((crate::enhance::label(&e), String::new()));
        }
        if parts.is_empty() {
            return None;
        }
        let want = parts.iter().map(|p| p.0.clone()).collect::<Vec<_>>().join(" y ");
        Some(if ctx == "link" {
            let has = parts.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join(" y ");
            lf!("Este video no tiene {want} (llega a {has}). Se descargará en la mejor calidad posible y la IA lo llevará a {want}. Puede tardar varios minutos.", "This video has no {want} (it goes up to {has}). It will download in the best quality there is and AI will take it to {want}. It can take several minutes.")
        } else {
            lf!("Los videos que no lleguen a {want} se descargarán en su mejor calidad y la IA los llevará a {want}. Puede tardar bastante.", "Videos that do not reach {want} will download in their best quality and AI will take them to {want}. It can take a while.")
        })
    }

    /// Without AI only a lower frame rate can be honored (plain FFmpeg).
    fn enhance_without_ai(&self) -> Option<crate::enhance::Enhance> {
        self.enhance().map(|e| crate::enhance::Enhance { height: None, fps_mul: None, ..e }).filter(|e| e.fps.is_some())
    }

    fn open_sheet(&mut self, ctx: &str, title: &str, text: String, items: Vec<MenuItem>, foot: &str) {
        let Some(ui) = self.ui() else { return };
        self.sheet_ctx = ctx.into();
        ui.set_menu_open(false);
        ui.set_sheet_art(matches!(ctx, "notice" | "ai-offer"));
        ui.set_sheet_title(title.into());
        ui.set_sheet_text(text.into());
        ui.set_sheet_foot(foot.into());
        ui.set_sheet_items(ModelRc::new(VecModel::from(items)));
        ui.set_sheet_icons(ModelRc::new(VecModel::<SharedString>::default()));
        ui.set_sheet_open(true);
    }

    fn close_sheet(&mut self) {
        self.sheet_ctx.clear();
        self.pending = None;
        if let Some(ui) = self.ui() {
            ui.set_sheet_open(false);
        }
    }

    fn item(value: &str, label: &str, note: &str, primary: bool) -> MenuItem {
        MenuItem { value: value.into(), label: label.into(), note: note.into(), on: primary, ai: false }
    }

    fn show_notice(&mut self, text: String) {
        let installed = crate::enhance::ai_installed();
        let go = if installed {
            Self::item("ai:go", tl!("Descargar con IA", "Download with AI"), "", true)
        } else {
            Self::item("ai:go", tl!("Instalar mejoradores IA y descargar", "Install AI enhancers and download"), tl!("unos 190 MB, una sola vez", "about 190 MB, once"), true)
        };
        self.open_sheet(
            "notice",
            tl!("Mejora con IA", "AI enhancement"),
            text,
            vec![go, Self::item("ai:plain", tl!("Sólo la mejor calidad del video", "Just the video's best quality"), "", false), Self::item("close", tl!("Cancelar", "Cancel"), "", false)],
            "",
        );
    }

    fn offer_ai(&mut self) {
        self.prefs.ai_offered = true;
        save_prefs(&self.prefs);
        self.open_sheet(
            "ai-offer",
            tl!("Mejoradores con IA", "AI enhancers"),
            ai_offer().into(),
            vec![
                Self::item("ai:install", tl!("Instalar", "Install"), tl!("unos 190 MB", "about 190 MB"), true),
                Self::item("close", tl!("Ahora no", "Not now"), tl!("se puede instalar luego en Ajustes", "you can install them later in Settings"), false),
            ],
            "",
        );
    }

    /// Repaints every text that was composed in Rust.
    fn apply_language(&mut self) {
        crate::i18n::apply(&settings::get(&self.app).language);
        let Some(ui) = self.ui() else { return };
        ui.global::<crate::L>().set_en(crate::i18n::en());
        self.render_quality();
        self.render_tracks();
        self.sync_channel_tools();
        self.render_count();
        self.render_grid();
        for id in self.jobs.keys().copied().collect::<Vec<_>>() {
            self.render_job(id);
        }
    }

    fn offer_reader(&mut self) {
        self.open_sheet(
            "reader",
            tl!("Perfiles de Instagram y X", "Instagram and X profiles"),
            tl!("Para listar sus videos Oval usa gallery-dl, un lector libre y gratuito, con tu propia sesión (cookies.txt en Videos con cuenta). Se instala una sola vez.", "To list their videos Oval uses gallery-dl, a free and open reader, with your own session (cookies.txt under Account videos). It installs only once.").into(),
            vec![
                Self::item("reader:install", tl!("Instalar lector", "Install reader"), tl!("unos 25 MB", "about 25 MB"), true),
                Self::item("close", tl!("Ahora no", "Not now"), "", false),
            ],
            "",
        );
    }

    fn install_reader(&mut self) {
        self.toast(tl!("Instalando el lector de perfiles…", "Installing the profile reader…"), false);
        let app = self.app.clone();
        async_runtime::spawn(async move {
            let r = crate::social::install(&app).await;
            later(move |c| match r {
                Ok(()) => c.load_channel(),
                Err(e) => c.toast(e, true),
            });
        });
    }

    fn sound(&self, s: crate::sound::Sound) {
        if settings::get(&self.app).sounds {
            crate::sound::play(s);
        }
    }

    /// Directo takes the color of the platform in the link.
    fn live_theme(&self, text: &str) {
        let Some(ui) = self.ui() else { return };
        match logic::platform(text) {
            Some(p) => {
                let [_, r, g, b] = p.rgb.to_be_bytes();
                ui.set_live_color(slint::Color::from_rgb_u8(r, g, b));
                let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b) > 150.0;
                let ink = if light { slint::Color::from_rgb_u8(11, 21, 18) } else { slint::Color::from_rgb_u8(255, 255, 255) };
                ui.set_live_ink(ink);
                ui.set_live_icon(p.icon.into());
                ui.set_live_name(p.name.into());
            }
            None => ui.set_live_name("".into()),
        }
    }

    fn open_settings(&mut self) {
        let s = settings::get(&self.app);
        let next = |list: &[&str], cur: &str| -> String {
            let i = list.iter().position(|v| *v == cur).unwrap_or(0);
            list[(i + 1) % list.len()].to_string()
        };
        let (profile, profile_note) = match s.profile.as_str() {
            "light" => (tl!("Ahorro", "Saver"), tl!("pocas conexiones, para redes lentas", "few connections, for slow networks")),
            "max" => (tl!("Rápida", "Fast"), tl!("muchas conexiones a la vez", "many connections at once")),
            _ => (tl!("Normal", "Normal"), tl!("equilibrada", "balanced")),
        };
        let items = vec![
            Self::item("style:toggle", if s.window_style == "window" { tl!("Forma: ventana normal", "Shape: normal window") } else { tl!("Forma: óvalo", "Shape: oval") }, tl!("para los que lloran por todo", "for those who cry about everything"), false),
            Self::item("icon:toggle", if s.icon == "circle" { tl!("Icono: círculo", "Icon: circle") } else { tl!("Icono: óvalo", "Icon: oval") }, "", false),
            Self::item(&format!("profile:{}", next(&["balanced", "max", "light"], &s.profile)), &lf!("Velocidad: {profile}", "Speed: {profile}"), profile_note, false),
            if crate::enhance::ai_installed() {
                {
                    let ups = crate::enhance::UPSCALERS;
                    let cur = ups.iter().find(|u| u.0 == s.ai_upscaler).unwrap_or(&ups[0]);
                    Self::item("ai:upscaler", &lf!("Reescalador: {}", "Upscaler: {}", cur.1), upscaler_note(cur.0, cur.2), false)
                }
            } else {
                Self::item("ai:install", tl!("Instalar mejoradores IA", "Install AI enhancers"), tl!("unos 190 MB · más resolución y FPS", "about 190 MB · more resolution and FPS"), false)
            },
            match &s.cookies {
                Some(_) => Self::item("cookies:clear", tl!("Videos con cuenta: activado", "Account videos: on"), tl!("toca para quitar las cookies", "tap to remove the cookies"), false),
                None => Self::item("cookies:import", tl!("Videos con cuenta", "Account videos"), tl!("privados o con edad: importa cookies.txt", "private or age-limited: import cookies.txt"), false),
            },
            Self::item(
                "language:next",
                &match s.language.as_str() {
                    "es" => "Idioma: Español".to_string(),
                    "en" => "Language: English".to_string(),
                    _ => lf!("Idioma: automático", "Language: automatic"),
                },
                "",
                false,
            ),
            Self::item("sound:toggle", if s.sounds { tl!("Sonidos: activados", "Sounds: on") } else { tl!("Sonidos: apagados", "Sounds: off") }, "", false),
            Self::item("update:check", tl!("Buscar actualizaciones", "Check for updates"), "", false),
        ];
        let icons: Vec<SharedString> = ["baby", "appicon", "bolt", "sparkle", "cookie", "globe", "speaker", "refresh"].iter().map(|k| icon_path(k).into()).collect();
        self.open_sheet("settings", "Oval", lf!("Edición X · versión {}", "X edition · version {}", env!("CARGO_PKG_VERSION")), items, tl!("Toca una opción para cambiarla", "Tap an option to change it"));
        if let Some(ui) = self.ui() {
            ui.set_sheet_icons(ModelRc::new(VecModel::from(icons)));
        }
    }

    fn sheet_pick(&mut self, value: &str) {
        let ctx = self.sheet_ctx.clone();
        if value != "close" {
            self.sound(crate::sound::Sound::Tick);
        }
        match value {
            "language:next" => {
                settings::update(&self.app, |s| {
                    s.language = match s.language.as_str() {
                        "auto" => "es",
                        "es" => "en",
                        _ => "auto",
                    }
                    .into();
                });
                self.apply_language();
                self.open_settings();
            }
            "sound:toggle" => {
                settings::update(&self.app, |s| s.sounds = !s.sounds);
                self.sound(crate::sound::Sound::Done);
                self.open_settings();
            }
            "reader:install" => {
                self.close_sheet();
                self.install_reader();
            }
            "close" => {
                if !self.sheet_ctx.is_empty() {
                    self.close_sheet();
                }
            }
            "ai:go" | "ai:plain" => {
                let use_ai = value == "ai:go";
                if let Some(text) = self.pending.take() {
                    self.close_sheet();
                    self.add_links_now(&text, use_ai);
                } else if ctx == "notice" {
                    self.close_sheet();
                    self.download_selection_now(use_ai);
                }
            }
            "ai:install" => {
                self.close_sheet();
                self.install_ai();
            }
            "ai:upscaler" => {
                let ups = crate::enhance::UPSCALERS;
                let s = settings::get(&self.app);
                let i = ups.iter().position(|u| u.0 == s.ai_upscaler).unwrap_or(0);
                let next = ups[(i + 1) % ups.len()].0.to_string();
                settings::update(&self.app, |s| s.ai_upscaler = next);
                self.open_settings();
            }
            "icon:toggle" => {
                settings::update(&self.app, |s| s.icon = if s.icon == "circle" { "oval".into() } else { "circle".into() });
                if let Some(ui) = self.ui() {
                    crate::window::set_icon(&ui, settings::get(&self.app).icon == "circle");
                }
                self.open_settings();
            }
            "style:toggle" => {
                settings::update(&self.app, |s| s.window_style = if s.window_style == "window" { "oval".into() } else { "window".into() });
                self.apply_style();
                self.open_settings();
            }
            "ai:style" => {
                settings::update(&self.app, |s| s.ai_anime = !s.ai_anime);
                self.open_settings();
            }
            "update:check" => {
                self.close_sheet();
                self.check_update(true);
            }
            "cookies:clear" => {
                settings::update(&self.app, |s| s.cookies = None);
                self.toast(tl!("Cookies quitadas", "Cookies removed"), false);
                self.open_settings();
            }
            "cookies:import" => {
                self.close_sheet();
                self.import_cookies();
            }
            v => {
                if let Some(x) = v.strip_prefix("container:") {
                    let x = x.to_string();
                    settings::update(&self.app, |s| s.container = x);
                } else if let Some(x) = v.strip_prefix("audio:") {
                    let x = x.to_string();
                    settings::update(&self.app, |s| s.audio_format = x);
                } else if let Some(x) = v.strip_prefix("profile:") {
                    let x = x.to_string();
                    settings::update(&self.app, |s| s.profile = x);
                } else if let Some(url) = v.strip_prefix("update:page:") {
                    open_url(url);
                    self.close_sheet();
                    return;
                } else if let Some(x) = v.strip_prefix("update:install:") {
                    let url = x.to_string();
                    self.close_sheet();
                    self.install_update(url);
                    return;
                }
                if ctx == "settings" {
                    self.open_settings();
                }
            }
        }
    }

    /// On every launch (quiet when up to date) and from Settings (says so).
    fn check_update(&mut self, manual: bool) {
        async_runtime::spawn(async move {
            let r = crate::update::latest().await;
            later(move |c| match r {
                Ok(rel) if crate::update::is_newer(&rel.tag_name, env!("CARGO_PKG_VERSION")) => {
                    let v = rel.tag_name.trim_start_matches('v').to_string();
                    let kind = crate::update::kind();
                    let asset = crate::update::pick_asset(kind, &rel.assets).cloned();
                    let text = lf!("Oval {v} está disponible (tenés {}). ¿Querés actualizar?", "Oval {v} is available (you have {}). Update now?", env!("CARGO_PKG_VERSION"));
                    let (items, foot) = match (kind, asset) {
                        (crate::update::Kind::Flatpak, _) => (
                            vec![Self::item("close", "Entendido", "", true)],
                            lf!("Instalado con Flatpak: actualiza con «flatpak update {}» o desde tu tienda de apps.", "Installed with Flatpak: update with «flatpak update {}» or from your app store.", crate::update::FLATPAK_ID),
                        ),
                        (_, Some(_)) => (
                            vec![
                                Self::item("update:install:go", tl!("Actualizar ahora", "Update now"), tl!("se reinicia al terminar", "restarts when done"), true),
                                Self::item("close", tl!("Ahora no", "Not now"), "", false),
                            ],
                            String::new(),
                        ),
                        (_, None) => (
                            vec![
                                Self::item(&format!("update:page:{}", rel.html_url), tl!("Abrir la descarga", "Open the download"), "", true),
                                Self::item("close", tl!("Ahora no", "Not now"), "", false),
                            ],
                            String::new(),
                        ),
                    };
                    c.release = Some(rel);
                    c.open_sheet("update", tl!("Nueva versión", "New version"), text, items, &foot);
                }
                Ok(_) if manual => c.toast(tl!("Estás en la última versión", "You are on the latest version"), false),
                Err(e) if manual => c.toast(lf!("No se pudo buscar actualizaciones: {e}", "Could not check for updates: {e}"), true),
                _ => {}
            });
        });
    }

    fn install_update(&mut self, _go: String) {
        let Some(rel) = self.release.clone() else { return };
        let Some(asset) = crate::update::pick_asset(crate::update::kind(), &rel.assets).cloned() else { return };
        self.toast(tl!("Descargando la actualización…", "Downloading the update…"), false);
        async_runtime::spawn(async move {
            let r = crate::update::install(&rel, &asset).await;
            later(move |c| match r {
                Ok(exe) => {
                    c.toast(tl!("Actualizado. Reiniciando…", "Updated. Restarting…"), false);
                    let _ = std::process::Command::new(exe).env("OVAL_UPDATED", "1").spawn();
                    let _ = slint::quit_event_loop();
                }
                Err(e) => c.toast(e, true),
            });
        });
    }

    /// Finished downloads survive a restart (the list is the history).
    fn save_history(&self) {
        let past = self.app.state::<Queue>().past();
        if let (Some(f), Ok(json)) = (history_file(), serde_json::to_vec(&past)) {
            let tmp = f.with_extension("tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &f);
            }
        }
    }

    /// Oval or regular window, from Settings.
    fn apply_style(&self) {
        if let Some(ui) = self.ui() {
            ui.set_squared(settings::get(&self.app).window_style == "window");
            crate::window::set_icon(&ui, settings::get(&self.app).icon == "circle");
        }
    }

    fn install_ai(&mut self) {
        if crate::enhance::ai_installed() {
            self.toast(tl!("Los mejoradores IA ya están instalados", "The AI enhancers are already installed"), false);
            return;
        }
        self.toast(tl!("Instalando mejoradores IA…", "Installing AI enhancers…"), false);
        let app = self.app.clone();
        async_runtime::spawn(async move {
            let r = crate::enhance::install_ai(&app).await;
            later(move |c| match r {
                Ok(()) => c.toast(tl!("Mejoradores IA instalados", "AI enhancers installed"), false),
                Err(e) => c.toast(e, true),
            });
        });
    }

    fn import_cookies(&mut self) {
        async_runtime::spawn(async move {
            let Some(f) = rfd::AsyncFileDialog::new()
                .set_title(tl!("Importar cookies.txt (formato Netscape)", "Import cookies.txt (Netscape format)"))
                .add_filter("cookies.txt", &["txt"])
                .pick_file()
                .await
            else {
                return;
            };
            let ok = cookies_file_valid(f.path());
            later(move |c| {
                if !ok {
                    c.toast(tl!("Ese archivo no es un cookies.txt (Netscape)", "That file is not a cookies.txt (Netscape)"), true);
                    return;
                }
                // Kept in Oval's folder: yt-dlp rewrites the jar it is given.
                let dest = config_dir().map(|d| d.join("cookies.txt"));
                match dest.map(|d| std::fs::copy(f.path(), &d).map(|_| d)) {
                    Some(Ok(d)) => {
                        settings::update(&c.app, |s| s.cookies = Some(d));
                        c.toast(tl!("Cookies importadas", "Cookies imported"), false);
                    }
                    _ => c.toast(tl!("No se pudieron copiar las cookies", "Could not copy the cookies"), true),
                }
            });
        });
    }
    // ---------------------------------------------------------- folder

    fn render_folder(&self) {
        let path = downloads::download_root(&self.app);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        if let Some(ui) = self.ui() {
            ui.set_folder_name(name.into());
        }
    }

    // ---------------------------------------------------------- channel

    fn sync_channel_tools(&self) {
        let Some(ui) = self.ui() else { return };
        let url = logic::normalize_url(&ui.get_channel_text());
        let sections = logic::channel_sections(url.as_deref());
        let cur = ui.get_section().to_string();
        let active = if sections.iter().any(|s| s.0 == cur) { cur } else { sections[0].0.to_string() };
        ui.set_sections(ModelRc::new(VecModel::from(
            sections
                .iter()
                .map(|(k, l)| Section { key: (*k).into(), label: (*l).into() })
                .collect::<Vec<_>>(),
        )));
        ui.set_section(active.into());
        ui.set_sections_visible(logic::channel_has_sections(url.as_deref()));
    }

    fn load_channel(&mut self) {
        let Some(ui) = self.ui() else { return };
        let Some(url) = logic::normalize_url(&ui.get_channel_text()) else {
            self.shake("channel");
            return;
        };
        self.sync_channel_tools();
        if let Some(sec) = logic::section_from_url(&url) {
            if logic::channel_sections(Some(&url)).iter().any(|s| s.0 == sec) {
                ui.set_section(sec.into());
            }
        }
        let section = ui.get_section().to_string();
        crate::channel::cancel(&self.app);
        let token = self.channel.token + 1;
        self.channel = Channel { token, loading: true, ..Channel::default() };
        thumbs::trim_to(&self.jobs.values().filter_map(|j| j.thumbnail.clone()).collect());
        ui.set_search_text("".into());
        self.render_grid();
        self.render_count();
        let app = self.app.clone();
        async_runtime::spawn(async move {
            let result = crate::channel::list(&app, &url, &section, token).await;
            later(move |c| {
                if c.channel.token != token {
                    return;
                }
                match result {
                    Ok(summary) => {
                        if let Some(n) = summary.channel {
                            c.channel.name = Some(n);
                        }
                        if summary.count == 0 {
                            c.toast(no_videos_hint(&url), true);
                        } else {
                            c.mark_downloaded(true);
                        }
                    }
                    Err(e) if e == "cancelled" => {}
                    Err(e) if e == crate::social::NEEDS_READER => c.offer_reader(),
                    Err(e) => {
                        let msg = channel_error_hint(&url, &e);
                        c.toast(msg, true);
                    }
                }
                c.channel.loading = false;
                c.render_count();
                c.render_grid();
            });
        });
    }

    fn on_batch(&mut self, v: Value) {
        let token = v.get("token").and_then(Value::as_u64).unwrap_or(0);
        if token != self.channel.token {
            return;
        }
        if let Some(n) = v.get("channel").and_then(Value::as_str) {
            self.channel.name = Some(n.to_string());
        }
        let entries: Vec<Entry> = v
            .get("entries")
            .cloned()
            .and_then(|e| serde_json::from_value(e).ok())
            .unwrap_or_default();
        let first = self.channel.entries.len();
        // Nothing starts selected: the user picks.
        self.channel.entries.extend(entries.into_iter().map(|e| Entry { off: true, ..e }));
        if self.channel.disk.is_some() {
            for i in first..self.channel.entries.len() {
                self.apply_disk(i);
            }
        } else if self.channel.name.is_some() && !self.channel.disk_asked {
            self.channel.disk_asked = true;
            self.read_disk(token, false);
        }
        self.refilter();
    }

    fn on_details(&mut self, v: Value) {
        let token = v.get("token").and_then(Value::as_u64).unwrap_or(0);
        if token != self.channel.token {
            return;
        }
        for it in v.get("items").and_then(Value::as_array).into_iter().flatten() {
            let Some(i) = it.get("index").and_then(Value::as_u64).map(|i| i as usize) else { continue };
            let Some(e) = self.channel.entries.get_mut(i) else { continue };
            if e.duration.is_none() {
                e.duration = it.get("duration").and_then(Value::as_f64);
            }
            if e.thumbnail.is_none() {
                e.thumbnail = it.get("thumbnail").and_then(Value::as_str).map(str::to_string);
            }
        }
        self.render_grid();
    }

    fn matches(&self, e: &Entry) -> bool {
        self.channel.query.is_empty() || logic::fold(&e.title).contains(&self.channel.query)
    }

    fn refilter(&mut self) {
        self.channel.shown = (0..self.channel.entries.len())
            .filter(|&i| self.matches(&self.channel.entries[i]))
            .collect();
        self.render_grid();
        self.render_count();
    }

    fn render_count(&self) {
        let Some(ui) = self.ui() else { return };
        let total = self.channel.entries.len();
        let sel = self.channel.entries.iter().filter(|e| !e.off).count();
        let (lead, rest) = if total == 0 {
            (String::new(), if self.channel.loading { "…".into() } else { String::new() })
        } else if !self.channel.query.is_empty() {
            (String::new(), format!("{} de {total}", self.channel.shown.len()))
        } else {
            (sel.to_string(), format!("/{total}"))
        };
        ui.set_count_lead(lead.into());
        ui.set_count_rest(rest.into());
        ui.set_search_placeholder(
            if self.channel.loading { tl!("Buscando vídeos…", "Looking for videos…") } else { tl!("Buscar", "Search") }.into(),
        );
        ui.set_selected(sel as i32);
        ui.set_channel_loading(self.channel.loading);
        ui.set_channel_filled(total > 0);
    }

    /// Builds only the rows in view (plus a margin): the grid is virtualized.
    fn render_grid(&self) {
        let Some(ui) = self.ui() else { return };
        let shown = &self.channel.shown;
        let rows = shown.len().div_ceil(3);
        ui.set_row_count(rows as i32);
        let (y, row_h) = self.channel.scroll;
        let row_h = if row_h > 1.0 { row_h } else { 108.0 };
        let first = ((y / row_h).floor() as isize - 2).max(0) as usize;
        let last = (((y + 280.0 * 2.0) / row_h).ceil() as usize + 2).min(rows);
        let tile = |k: usize| -> TileView {
            let Some(&i) = shown.get(k) else { return TileView::default() };
            let e = &self.channel.entries[i];
            let thumb = e.thumbnail.as_deref().filter(|t| !t.is_empty() && !thumbs::failed(t));
            let img = thumb.and_then(thumbs::get);
            if let (Some(t), None) = (thumb, &img) {
                thumbs::request(t, |_| with(|c| c.render_grid()));
            }
            TileView {
                index: i as i32,
                title: e.title.clone().into(),
                dur: e.duration.filter(|d| *d > 0.0).map(logic::stamp).unwrap_or_default().into(),
                has_thumb: img.is_some(),
                thumb: img.unwrap_or_default(),
                hue: ((i * 47) % 360) as f32,
                off: e.off,
                have: e.have,
                partial: e.partial && !e.have,
                tag: if e.have { tl!("Ya descargado", "Downloaded") } else { tl!("A medias · se continúa", "Partial · resumes") }.into(),
                used: true,
            }
        };
        let new: Vec<TileRow> = (first..last)
            .map(|r| TileRow { row: r as i32, a: tile(r * 3), b: tile(r * 3 + 1), c: tile(r * 3 + 2) })
            .collect();
        // Update in place where the row is unchanged in position, so tiles
        // keep their state; replace the rest.
        let m = &self.rows;
        let same_window = m.row_count() == new.len()
            && m.row_data(0).map(|r| r.row) == new.first().map(|r| r.row);
        if same_window {
            for (i, r) in new.into_iter().enumerate() {
                m.set_row_data(i, r);
            }
        } else {
            m.set_vec(new);
        }
    }

    fn toggle_tile(&mut self, i: usize, shift: bool) {
        let Some(e) = self.channel.entries.get(i) else { return };
        let off = !e.off;
        match (shift, self.channel.last) {
            (true, Some(last)) => {
                let (a, b) = (last.min(i), last.max(i));
                for k in a..=b {
                    self.channel.entries[k].off = off;
                }
            }
            _ => self.channel.entries[i].off = off,
        }
        self.channel.last = Some(i);
        self.sound(crate::sound::Sound::Tick);
        self.render_grid();
        self.render_count();
    }

    fn select(&mut self, on: bool) {
        self.sound(crate::sound::Sound::Tick);
        for i in self.channel.shown.clone() {
            let e = &mut self.channel.entries[i];
            if on {
                if !e.have {
                    e.off = false;
                }
            } else {
                e.off = true;
            }
        }
        self.render_grid();
        self.render_count();
    }

    fn download_selection(&mut self) {
        if let Some(msg) = self.needs_ai("channel") {
            self.show_notice(msg);
            return;
        }
        self.download_selection_now(crate::enhance::ai_installed());
    }

    fn download_selection_now(&mut self, use_ai: bool) {
        let enhance = if use_ai { self.enhance() } else { self.enhance_without_ai() };
        let items: Vec<NewJob> = self
            .channel
            .entries
            .iter()
            .filter(|e| !e.off)
            .map(|e| NewJob {
                url: e.url.clone(),
                title: Some(e.title.clone()),
                thumbnail: e.thumbnail.clone(),
                enhance: enhance.clone(),
                ..NewJob::default()
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let n = items.len();
        let q = self.quality("channel");
        let folder = self.channel.name.clone();
        self.app.state::<Queue>().add(&self.app, items, self.mode(), q.as_deref(), folder.as_deref(), false);
        self.set_tab("link");
        self.toast(lf!("{n} {} en cola", "{n} {} queued", if n == 1 { tl!("vídeo", "video") } else { tl!("vídeos", "videos") }), false);
    }

    // ---------------------------------------------------------- on disk

    fn read_disk(&self, token: u64, announce: bool) {
        let app = self.app.clone();
        let folder = self.channel.name.clone();
        async_runtime::spawn(async move {
            let d = tokio::task::spawn_blocking(move || downloads::on_disk(&app, folder.as_deref())).await;
            let Ok(d) = d else { return };
            let disk = Disk {
                ids: d.ids.into_iter().collect(),
                partial: d.partial.into_iter().collect(),
                exact: d.names.iter().map(|n| logic::title_key(n)).filter(|k| !k.is_empty()).collect(),
                long: d.names.iter().map(|n| logic::title_key(n)).filter(|k| k.len() >= 24).collect(),
            };
            later(move |c| {
                if c.channel.token != token {
                    return;
                }
                c.channel.disk = Some(disk);
                // Files deleted since: tiles stop being yellow.
                for e in c.channel.entries.iter_mut() {
                    e.have = false;
                    e.partial = false;
                }
                let (mut have, mut partial) = (0, 0);
                for i in 0..c.channel.entries.len() {
                    match c.apply_disk(i) {
                        Some("have") => have += 1,
                        Some(_) => partial += 1,
                        None => {}
                    }
                }
                if announce && (have > 0 || partial > 0) {
                    let mut parts = Vec::new();
                    if have > 0 {
                        parts.push(lf!("{have} {} (en amarillo)", "{have} {} (in yellow)",
                            if have == 1 { tl!("ya está descargado", "already downloaded") } else { tl!("ya están descargados", "already downloaded") }
                        ));
                    }
                    if partial > 0 {
                        parts.push(lf!("{partial} a medias, se continúan", "{partial} partial, will resume"));
                    }
                    c.toast(parts.join(" · "), false);
                }
                c.render_grid();
                c.render_count();
            });
        });
    }

    fn apply_disk(&mut self, i: usize) -> Option<&'static str> {
        let d = self.channel.disk.as_ref()?;
        let e = &self.channel.entries[i];
        let key = logic::title_key(&e.title);
        let state = if d.ids.contains(&e.id)
            || (!key.is_empty() && (d.exact.contains(&key) || d.long.iter().any(|k| key.starts_with(k.as_str()))))
        {
            Some("have")
        } else if d.partial.contains(&e.id) {
            Some("partial")
        } else {
            None
        };
        let e = &mut self.channel.entries[i];
        match state {
            Some("have") => {
                if !e.have {
                    e.have = true;
                    e.off = true;
                }
            }
            Some(_) => e.partial = true,
            None => {}
        }
        state
    }

    fn mark_downloaded(&mut self, announce: bool) {
        self.read_disk(self.channel.token, announce);
    }

    fn refresh_disk_soon(&mut self) {
        if self.channel.entries.is_empty() || self.channel.loading {
            return;
        }
        let token = self.channel.token;
        Timer::single_shot(Duration::from_millis(600), move || {
            with(move |c| {
                if c.channel.token == token {
                    c.mark_downloaded(false);
                }
            })
        });
    }

    // ---------------------------------------------------------- clipboard

    fn suggest_from_clipboard(&mut self) {
        let Some(ui) = self.ui() else { return };
        let current = match self.prefs.tab.as_str() {
            "channel" => ui.get_channel_text(),
            "live" => ui.get_live_text(),
            _ => ui.get_link_text(),
        };
        if !current.is_empty() {
            return;
        }
        let Some(text) = clipboard_text() else { return };
        let text = text.trim().to_string();
        if text.is_empty() || text == self.last_clip || text.len() > 2000 {
            return;
        }
        self.last_clip = text.clone();
        let lower = text.to_ascii_lowercase();
        if let Some(url) = logic::normalize_url(&text).filter(|_| lower.starts_with("http")) {
            let url: SharedString = url.into();
            match self.prefs.tab.as_str() {
                "channel" => {
                    ui.set_channel_text(url);
                    self.sync_channel_tools();
                }
                "live" => ui.set_live_text(url),
                _ => {
                    ui.set_link_text(url.clone());
                    self.probe_tracks(&url);
                }
            }
        }
    }
}

/// A Netscape cookie jar: a header comment or tab-separated 7-field lines.
fn cookies_file_valid(p: &std::path::Path) -> bool {
    let Ok(text) = std::fs::read_to_string(p) else { return false };
    text.starts_with("# Netscape HTTP Cookie File")
        || text.starts_with("# HTTP Cookie File")
        || text.lines().any(|l| !l.starts_with('#') && l.split('\t').count() == 7)
}

/// Opens a web page in the default browser.
fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Icon outlines for the settings rows (24x24, same style as ui/app.slint).
fn icon_path(name: &str) -> &'static str {
    match name {
        "baby" => "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17z M12 3.5c-1.2 1.2 .6 2.4-.4 3.4 M7.8 10.2l2 .9M16.2 10.2l-2 .9 M9.6 16.6a2.4 2 0 0 1 4.8 0z M8.2 12.6v2.6",
        "bolt" => "M13 3L5.5 13.5h5.5l-1 7.5 7.5-10.5h-5.5z",
        "sparkle" => "M12 3.5l1.9 5.6 5.6 1.9-5.6 1.9-1.9 5.6-1.9-5.6-5.6-1.9 5.6-1.9z M19 16v4M17 18h4",
        "cookie" => "M12 3a9 9 0 1 0 9 9 3 3 0 0 1-3-3 3 3 0 0 1-3-3 3 3 0 0 1-3-3z M9 11h.1M14 15h.1M9 16h.1",
        "appicon" => "M2.5 12a9.5 7 0 1 0 19 0a9.5 7 0 1 0-19 0z M12 8.500v6 M9.500 12.500l2.500 2.500 2.500-2.500",
        "globe" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M3 12h18 M12 3a13 13 0 0 1 0 18 M12 3a13 13 0 0 0 0 18",
        "speaker" => "M4 9.5h3.5L12 6v12l-4.5-3.5H4z M15.5 9a4 4 0 0 1 0 6 M18 6.5a7.5 7.5 0 0 1 0 11",
        "refresh" => "M19.5 12a7.5 7.5 0 1 1-2.2-5.3 M19.5 4.5v4.5h-4.5",
        _ => "",
    }
}

fn history_file() -> Option<PathBuf> {
    prefs_file().map(|f| f.with_file_name("history.json"))
}

fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// What to tell the user when a profile listed nothing.
fn no_videos_hint(url: &str) -> String {
    if logic::instagram_profile(url).is_some() {
        tl!("Instagram no mostró publicaciones: puede requerir sesión (importa cookies.txt) o el perfil es privado", "Instagram showed no posts: it may need a session (import cookies.txt) or the profile is private").into()
    } else {
        tl!("No se encontraron vídeos", "No videos found").into()
    }
}

fn channel_error_hint(url: &str, e: &str) -> String {
    if logic::instagram_profile(url).is_some() && crate::social::profile(url).is_none() {
        let low = e.to_lowercase();
        if low.contains("unable to extract") {
            return tl!("El lector de perfiles de Instagram de yt-dlp está roto ahora mismo. Pega enlaces de publicaciones en Enlace (con cookies.txt si piden sesión).", "yt-dlp's Instagram profile reader is broken right now. Paste post links under Link (with cookies.txt if they ask for a session).").into();
        }
        if low.contains("empty media") || low.contains("login") || low.contains("sign in") || low.contains("sesión") || low.contains("cookies") || low.contains("rate") {
            return tl!("Instagram pide iniciar sesión para listar el perfil. Pega enlaces de publicaciones sueltas en Enlace.", "Instagram asks to sign in to list the profile. Paste single post links under Link.").into();
        }
        return lf!("Instagram: {e}. Puedes pegar enlaces de publicaciones sueltas en Enlace.", "Instagram: {e}. You can paste single post links under Link.");
    }
    e.to_string()
}

// ------------------------------------------------------------------ run

pub fn run(guard: crate::instance::Guard) -> Result<(), String> {
    slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|a| {
            a.with_transparent(true)
                .with_decorations(false)
                .with_title("Oval")
        })
        .select()
        .map_err(|e| e.to_string())?;

    crate::update::cleanup();
    let app = crate::host();
    let ui = AppWindow::new().map_err(|e| e.to_string())?;
    let prefs = load_prefs();

    // Size: the remembered one, never smaller than the minimum (0.5.x bug).
    if let Some((w, h)) = prefs.size {
        // Always opens round: the saved size keeps its scale, not its shape.
        let side = w.max(h);
        let (w, h) = window::clamp_size(side, side, None);
        ui.window().set_size(slint::LogicalSize::new(w, h));
    }

    let link_model = Rc::new(VecModel::<JobView>::default());
    let live_model = Rc::new(VecModel::<JobView>::default());
    let rows = Rc::new(VecModel::<TileRow>::default());
    ui.set_link_jobs(ModelRc::from(link_model.clone()));
    ui.set_live_jobs(ModelRc::from(live_model.clone()));
    ui.set_rows(ModelRc::from(rows.clone()));
    ui.set_version(format!("v{}", env!("CARGO_PKG_VERSION")).into());
    ui.set_concurrency(settings::get(&app).concurrency as i32);

    CTL.with(|c| {
        *c.borrow_mut() = Some(Ctl {
            app: app.clone(),
            ui: ui.as_weak(),
            prefs: prefs.clone(),
            jobs: BTreeMap::new(),
            link_model,
            live_model,
            rows,
            engine: serde_json::from_value(serde_json::to_value(crate::engine::status()).unwrap_or_default())
                .unwrap_or_default(),
            channel: Channel::default(),
            tracks: Tracks::default(),
            menu_ctx: String::new(),
            sheet_ctx: String::new(),
            release: None,
            pending: None,
            last_clip: String::new(),
            toast: Timer::default(),
            track_timer: Timer::default(),
        })
    });

    // Engine events arrive on any thread; they are applied on the UI thread.
    app.on_event(|event, v| {
        let event = event.to_string();
        let _ = slint::invoke_from_event_loop(move || with(move |c| c.on_event(&event, v)));
    });

    with(|c| {
        c.set_mode(&c.prefs.mode.clone());
        c.set_tab(&c.prefs.tab.clone());
        c.render_engine();
        c.render_folder();
        c.sync_channel_tools();
        c.render_count();
        let past: Vec<crate::downloads::Past> = history_file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        c.app.state::<Queue>().restore(&c.app, past);
        for j in c.app.state::<Queue>().list() {
            if let Ok(v) = serde_json::to_value(&j) {
                c.on_event("job", v);
            }
        }
        c.suggest_from_clipboard();
        // Offered once: the optional AI pack.
        if !c.prefs.ai_offered && !crate::enhance::ai_installed() {
            c.offer_ai();
        }
        c.apply_style();
        c.check_update(false);
    });

    wire(&ui);

    // Background pieces, as in the Tauri app's setup.
    crate::bridge::start(app.clone());
    #[cfg(windows)]
    {
        let a = app.clone();
        crate::platform::keep_awake_while(move || a.state::<Queue>().busy());
    }
    async_runtime::spawn(crate::engine::warm_up(app.clone()));
    let weak = ui.as_weak();
    crate::instance::serve(guard, move || {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                window::bring_to_front(&ui);
            }
        });
    });

    // ~30 Hz: click-through outside the ellipse.
    let mut ct = window::ClickThrough::new();
    let ct_timer = Timer::default();
    let weak = ui.as_weak();
    ct_timer.start(TimerMode::Repeated, Duration::from_millis(33), move || {
        if let Some(ui) = weak.upgrade() {
            ct.tick(&ui);
        }
    });

    // 2 Hz: clipboard suggestion on focus, and remembering a real size.
    let watch = Timer::default();
    let weak = ui.as_weak();
    let mut focused = false;
    let mut last_size: Option<(f32, f32)> = prefs.size;
    let mut pending: Option<((f32, f32), u8)> = None;
    watch.start(TimerMode::Repeated, Duration::from_millis(500), move || {
        let Some(ui) = weak.upgrade() else { return };
        let f = window::has_focus(&ui);
        if f && !focused {
            with(|c| c.suggest_from_clipboard());
        }
        focused = f;
        // Debounced: save once the size has been stable for a second.
        if let Some(size) = window::savable_size(&ui) {
            if Some(size) != last_size {
                match pending {
                    Some((p, n)) if p == size && n >= 1 => {
                        last_size = Some(size);
                        pending = None;
                        with(move |c| {
                            c.prefs.size = Some(size);
                            save_prefs(&c.prefs);
                        });
                    }
                    Some((p, n)) if p == size => pending = Some((p, n + 1)),
                    _ => pending = Some((size, 0)),
                }
            }
        }
    });

    ui.run().map_err(|e| e.to_string())?;
    drop((ct_timer, watch));
    shutdown(&app);
    Ok(())
}

/// Closing Oval: live recordings are stopped and finalized first, so what was
/// recorded is kept; every other engine process dies with the job object.
fn shutdown(app: &AppHandle) {
    let queue = app.state::<Queue>();
    let live: Vec<u64> = queue
        .list()
        .into_iter()
        .filter(|j| j.live && serde_json::to_value(j.status).ok().and_then(|v| v.as_str().map(str::to_string)).as_deref() == Some("downloading"))
        .map(|j| j.id)
        .collect();
    if live.is_empty() {
        return;
    }
    for id in &live {
        queue.stop_live(app, *id);
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        let busy = queue.list().into_iter().any(|j| {
            live.contains(&j.id)
                && matches!(
                    serde_json::to_value(j.status).ok().and_then(|v| v.as_str().map(str::to_string)).as_deref(),
                    Some("downloading" | "processing" | "starting")
                )
        });
        if !busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn wire(ui: &AppWindow) {
    let weak = ui.as_weak();
    let w = move || weak.upgrade();

    ui.on_drag({ let w = w.clone(); move || { if let Some(ui) = w() { window::drag(&ui) } } });
    ui.on_resize_grip({ let w = w.clone(); move || { if let Some(ui) = w() { window::resize_grip(&ui) } } });
    ui.on_reset_size({ let w = w.clone(); move || { if let Some(ui) = w() { window::reset_size(&ui) } } });
    ui.on_minimize({ let w = w.clone(); move || { if let Some(ui) = w() { window::minimize(&ui) } } });
    ui.on_quit(|| {
        let _ = slint::quit_event_loop();
    });

    ui.on_set_tab(|t| with(move |c| c.set_tab(&t)));
    ui.on_set_mode(|m| with(move |c| c.set_mode(&m)));
    ui.on_submit_link({
        let w = w.clone();
        move |text| {
            let w = w.clone();
            with(move |c| {
                if c.add_links(&text) {
                    c.last_clip = text.trim().to_string();
                    if let Some(ui) = w() {
                        ui.set_link_text("".into());
                    }
                    c.probe_tracks("");
                }
            })
        }
    });
    ui.on_submit_live({
        let w = w.clone();
        move |text| {
            let w = w.clone();
            with(move |c| {
                let Some(url) = logic::normalize_url(&text) else {
                    c.shake("live");
                    c.toast(tl!("Eso no parece un enlace", "That does not look like a link"), true);
                    return;
                };
                c.start_recording(&url);
                c.last_clip = text.trim().to_string();
                if let Some(ui) = w() {
                    ui.set_live_text("".into());
                }
            })
        }
    });
    ui.on_submit_channel(|_| with(|c| c.load_channel()));
    ui.on_paste({
        let w = w.clone();
        move || {
            let w = w.clone();
            with(move |c| {
                let Some(ui) = w() else { return };
                if let Some(t) = clipboard_text() {
                    ui.set_link_text(t.trim().into());
                }
                ui.invoke_focus_tab_input();
                let t = ui.get_link_text().to_string();
                c.probe_tracks(&t);
            })
        }
    });
    ui.on_link_edited(|t| with(move |c| c.probe_tracks(&t)));
    ui.global::<crate::L>().set_en(crate::i18n::en());
    ui.on_live_edited(|t| with(move |c| c.live_theme(&t)));
    ui.on_channel_edited(|_| with(|c| c.sync_channel_tools()));
    ui.on_pick_section({
        let w = w.clone();
        move |key| {
            let w = w.clone();
            with(move |c| {
                let Some(ui) = w() else { return };
                ui.set_section(key.clone());
                if let Some(url) = logic::normalize_url(&ui.get_channel_text()) {
                    ui.set_channel_text(logic::with_section(&url, &key).into());
                }
                if !ui.get_channel_text().is_empty() {
                    c.load_channel();
                }
            })
        }
    });
    ui.on_search_edited(|t| {
        with(move |c| {
            c.channel.query = logic::fold(t.trim());
            c.refilter();
        })
    });
    ui.on_select_all(|| with(|c| c.select(true)));
    ui.on_select_none(|| with(|c| c.select(false)));
    ui.on_tile_toggled(|i, shift| with(move |c| c.toggle_tile(i as usize, shift)));
    ui.on_grid_scrolled(|y, row_h| {
        with(move |c| {
            let scroll = (y.max(0.0), row_h);
            let before = c.channel.scroll;
            c.channel.scroll = scroll;
            // Only rebuild when the first visible row changes.
            if before.1 != row_h || (before.0 / row_h.max(1.0)).floor() != (scroll.0 / row_h.max(1.0)).floor() {
                c.render_grid();
            }
        })
    });
    ui.on_download_selection(|| with(|c| c.download_selection()));
    ui.on_open_menu(|ctx| with(move |c| c.open_menu(&ctx)));
    ui.on_open_settings(|| with(|c| c.open_settings()));
    ui.on_fps_custom(|t| with(move |c| c.fps_custom(&t)));
    ui.on_sheet_pick(|v| with(move |c| c.sheet_pick(&v)));
    ui.on_menu_pick(|v| with(move |c| c.menu_pick(&v)));

    ui.on_job_toggle(|id| {
        with(move |c| {
            let id = id as u64;
            let Some(j) = c.jobs.get(&id).cloned() else { return };
            let q = c.app.state::<Queue>();
            if j.status == "error" || j.status == "paused" {
                q.resume(&c.app, id);
            } else if j.live {
                q.stop_live(&c.app, id);
            } else {
                q.pause(&c.app, id);
            }
        })
    });
    ui.on_job_cancel(|id| with(move |c| c.app.state::<Queue>().cancel(&c.app, id as u64)));
    ui.on_job_trash(|id| {
        // The bin deletes the file; the x only takes it off the list.
        with(move |c| match c.app.state::<Queue>().delete_file(&c.app, id as u64) {
            Ok(()) => {
                c.toast(tl!("Video enviado a la papelera", "Video moved to the trash"), false);
                c.mark_downloaded(false);
            }
            Err(e) => c.toast(e, true),
        })
    });
    ui.on_job_open(|id| {
        with(move |c| {
            if let Some(p) = c.app.state::<Queue>().path_of(id as u64) {
                crate::platform::reveal(&p);
            }
        })
    });
    ui.on_open_folder(|| {
        with(|c| {
            let p = downloads::download_root(&c.app);
            let _ = std::fs::create_dir_all(&p);
            crate::platform::reveal(&p);
        })
    });
    ui.on_change_folder(|| {
        with(|c| {
            let app = c.app.clone();
            async_runtime::spawn(async move {
                let start = Some(downloads::download_root(&app));
                let Some(path) = crate::pick_folder(&app, tl!("Carpeta de descargas", "Download folder"), start).await else { return };
                settings::update(&app, |s| s.folder = Some(path.clone()));
                later(move |c| {
                    c.render_folder();
                    c.toast(lf!("Se guardará en {}", "Will be saved to {}", path.display()), false);
                });
            });
        })
    });
    ui.on_clear_finished(|| with(|c| c.app.state::<Queue>().clear_finished(&c.app)));
    ui.on_less({ let w = w.clone(); move || step(&w, -1) });
    ui.on_more({ let w = w.clone(); move || step(&w, 1) });
    ui.on_escape(|| {});
}

fn step(w: &impl Fn() -> Option<AppWindow>, delta: i32) {
    let Some(ui) = w() else { return };
    let n = (ui.get_concurrency() + delta).clamp(1, 8) as u32;
    with(move |c| {
        let s = settings::update(&c.app, |s| s.concurrency = n);
        downloads::schedule(&c.app);
        if let Some(ui) = c.ui() {
            ui.set_concurrency(s.concurrency as i32);
        }
    });
}
