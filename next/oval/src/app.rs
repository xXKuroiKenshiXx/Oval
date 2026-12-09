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

const Q_VIDEO: &[(&str, &str, &str)] = &[
    ("", "Máxima", "Máx"),
    ("light", "Liviano · hasta 720p", "Liviano"),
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
        let v = self.qvalue(self.qkey(ctx));
        (!v.is_empty()).then(|| v.to_string())
    }

    fn render_quality(&self) {
        let Some(ui) = self.ui() else { return };
        let label = |key: &str| {
            let v = self.qvalue(key);
            let list = Self::qlist(key);
            list.iter().find(|q| q.0 == v).unwrap_or(&list[0]).2.to_string()
        };
        let m = self.qkey("link");
        ui.set_q_link(label(m).into());
        ui.set_q_channel(label(m).into());
        ui.set_q_live(label("live").into());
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
                "queued" | "starting" => (false, "".into(), "Conectando al directo…".into(), "".into()),
                "downloading" => (
                    true,
                    logic::stamp(j.elapsed),
                    tail(join(vec![
                        logic::bytes(j.downloaded),
                        if j.speed > 0.0 { logic::mbps(j.speed) } else { String::new() },
                    ])),
                    "".into(),
                ),
                "processing" => (false, "".into(), "Guardando la grabación…".into(), "".into()),
                "done" => (
                    false,
                    "Guardado".into(),
                    tail(join(vec![
                        if j.elapsed > 0.0 { logic::stamp(j.elapsed) } else { String::new() },
                        logic::bytes(j.total),
                        "clic para mostrar".into(),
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
            "queued" => (false, "".into(), "En cola".into(), "".into()),
            "starting" => (false, "".into(), "Conectando…".into(), "".into()),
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
                if j.mode == "audio" { "Convirtiendo a MP3…" } else { "Uniendo vídeo y audio…" }.into(),
                "".into(),
            ),
            "paused" => (false, "".into(), join(vec!["En pausa".into(), pct, size]), "".into()),
            "done" => (
                false,
                "Listo".into(),
                tail(join(vec![logic::bytes(j.total), "clic para mostrar".into()])),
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
            "stop" => "Detener y guardar",
            _ => "Pausar",
        };
        let stop_title = if j.status == "done" {
            "Quitar de la lista"
        } else if j.live {
            "Descartar grabación"
        } else {
            "Cancelar"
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
                }
            }
            "job-removed" => {
                if let Some(id) = v.as_u64() {
                    self.remove_job(id);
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

    fn add_links(&mut self, text: &str) -> bool {
        let urls = logic::extract_urls(text);
        if urls.is_empty() {
            self.shake("link");
            self.toast("Eso no parece un enlace", true);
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
            self.toast("Es un directo: grabando", false);
            return true;
        }
        let single = urls.len() == 1;
        for url in &urls {
            if logic::is_live(url) {
                self.start_recording(url);
            } else {
                let audio = (single && self.tracks.url == *url && !self.tracks.lang.is_empty())
                    .then(|| self.tracks.lang.clone());
                let item = NewJob { url: url.clone(), audio, ..NewJob::default() };
                let q = self.quality("link");
                self.app.state::<Queue>().add(&self.app, vec![item], self.mode(), q.as_deref(), None, false);
            }
        }
        if urls.len() > 1 {
            self.toast(format!("{} descargas en cola", urls.len()), false);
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
                if let Ok(list) = crate::tracks::list(&app, &url).await {
                    later(move |c| {
                        if c.tracks.ticket == ticket {
                            c.tracks.list = list;
                            c.render_tracks();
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
        let items: Vec<MenuItem> = if ctx == "track" {
            ui.set_menu_title("PISTA DE AUDIO".into());
            std::iter::once(MenuItem {
                value: "".into(),
                label: "Automática".into(),
                note: "la principal del video".into(),
                on: self.tracks.lang.is_empty(),
            })
            .chain(self.tracks.list.iter().map(|t| MenuItem {
                value: t.lang.clone().into(),
                label: t.label.clone().into(),
                note: if t.original { "original".into() } else { "".into() },
                on: t.lang == self.tracks.lang,
            }))
            .collect()
        } else {
            let key = self.qkey(ctx);
            ui.set_menu_title(if key == "audio" { "CALIDAD DE AUDIO" } else { "CALIDAD DE VIDEO" }.into());
            let cur = self.qvalue(key).to_string();
            let s = settings::get(&self.app);
            let formats: &[(&str, &str, &str)] = match key {
                "audio" => &[
                    ("mp3", "MP3", "compatible con todo"),
                    ("m4a", "M4A", "AAC, sin recodificar en YouTube"),
                    ("opus", "Opus", "el audio original de YouTube"),
                    ("wav", "WAV", "sin pérdida del archivo; no mejora la fuente"),
                    ("flac", "FLAC", "sin pérdida del archivo; no mejora la fuente"),
                ],
                "video" => &[
                    ("mp4", "MP4", "abre en todos lados"),
                    ("mkv", "MKV", "cualquier códec, sin recodificar"),
                    ("webm", "WebM", "prefiere VP9 + Opus"),
                ],
                _ => &[],
            };
            let fmt_cur = if key == "audio" { s.audio_format.clone() } else { s.container.clone() };
            let extra: Vec<MenuItem> = formats
                .iter()
                .map(|(v, l, n)| MenuItem {
                    value: format!("fmt:{v}").into(),
                    label: format!("Formato {l}").into(),
                    note: (*n).into(),
                    on: *v == fmt_cur,
                })
                .chain(
                    [
                        ("light", "Red lenta", "2 por descarga, 8 en total"),
                        ("balanced", "Equilibrado", "8 por descarga, 32 en total"),
                        ("max", "Máximo", "16 por descarga, 64 en total"),
                    ]
                    .iter()
                    .filter(|_| key != "live")
                    .map(|(v, l, n)| MenuItem {
                        value: format!("profile:{v}").into(),
                        label: format!("Perfil {l}").into(),
                        note: (*n).into(),
                        on: s.profile == *v,
                    }),
                )
                .chain(std::iter::once(match &s.cookies {
                    Some(p) => MenuItem {
                        value: "cookies:clear".into(),
                        label: "Quitar cookies.txt".into(),
                        note: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().into(),
                        on: true,
                    },
                    None => MenuItem {
                        value: "cookies:import".into(),
                        label: "Importar cookies.txt…".into(),
                        note: "sitios con sesión".into(),
                        on: false,
                    },
                }))
                .collect();
            Self::qlist(key)
                .iter()
                .map(|(v, label, _)| MenuItem {
                    value: (*v).into(),
                    label: (*label).into(),
                    note: match *v {
                        "" => "la mejor disponible",
                        "light" => "menor bitrate; tamaño según el sitio",
                        _ => "",
                    }
                    .into(),
                    on: *v == cur,
                })
                .chain(extra)
                .collect()
        };
        ui.set_menu_items(ModelRc::new(VecModel::from(items)));
        ui.set_menu_ctx(ctx.into());
        ui.set_menu_open(true);
    }

    fn menu_pick(&mut self, value: &str) {
        if let Some(fmt) = value.strip_prefix("fmt:") {
            let audio = self.prefs.mode == "audio";
            let fmt = fmt.to_string();
            settings::update(&self.app, |s| {
                if audio { s.audio_format = fmt.clone() } else { s.container = fmt.clone() }
            });
            if fmt == "wav" || fmt == "flac" {
                self.toast("Sin pérdida desde aquí: la calidad sigue siendo la del sitio", false);
            }
        } else if let Some(p) = value.strip_prefix("profile:") {
            let p = p.to_string();
            settings::update(&self.app, |s| s.profile = p.clone());
        } else if value == "cookies:clear" {
            settings::update(&self.app, |s| s.cookies = None);
            self.toast("Cookies quitadas", false);
        } else if value == "cookies:import" {
            let app = self.app.clone();
            async_runtime::spawn(async move {
                let Some(f) = rfd::AsyncFileDialog::new()
                    .set_title("Importar cookies.txt (formato Netscape)")
                    .add_filter("cookies.txt", &["txt"])
                    .pick_file()
                    .await
                else {
                    return;
                };
                let ok = cookies_file_valid(f.path());
                later(move |c| {
                    if !ok {
                        c.toast("Ese archivo no es un cookies.txt (Netscape)", true);
                        return;
                    }
                    // Kept in Oval's folder: yt-dlp rewrites the jar it is given.
                    let dest = dirs::config_dir().map(|d| d.join("Oval").join("cookies.txt"));
                    match dest.map(|d| std::fs::copy(f.path(), &d).map(|_| d)) {
                        Some(Ok(d)) => {
                            settings::update(&c.app, |s| s.cookies = Some(d));
                            c.toast("Cookies importadas", false);
                        }
                        _ => c.toast("No se pudieron copiar las cookies", true),
                    }
                });
            });
        } else if self.menu_ctx == "track" {
            self.tracks.lang = value.into();
            self.render_tracks();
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
        self.channel.entries.extend(entries);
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
            if self.channel.loading { "Buscando vídeos…" } else { "Buscar en el canal" }.into(),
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
                tag: if e.have { "Ya descargado" } else { "A medias · se continúa" }.into(),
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
        self.render_grid();
        self.render_count();
    }

    fn select(&mut self, on: bool) {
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
        let items: Vec<NewJob> = self
            .channel
            .entries
            .iter()
            .filter(|e| !e.off)
            .map(|e| NewJob {
                url: e.url.clone(),
                title: Some(e.title.clone()),
                thumbnail: e.thumbnail.clone(),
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
        self.toast(format!("{n} {} en cola", if n == 1 { "vídeo" } else { "vídeos" }), false);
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
                        parts.push(format!(
                            "{have} {} (en amarillo)",
                            if have == 1 { "ya está descargado" } else { "ya están descargados" }
                        ));
                    }
                    if partial > 0 {
                        parts.push(format!("{partial} a medias, se continúan"));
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

fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// What to tell the user when a profile listed nothing.
fn no_videos_hint(url: &str) -> String {
    if logic::instagram_profile(url).is_some() {
        "Instagram no mostró publicaciones: puede requerir sesión (importa cookies.txt) o el perfil es privado".into()
    } else {
        "No se encontraron vídeos".into()
    }
}

fn channel_error_hint(url: &str, e: &str) -> String {
    if logic::instagram_profile(url).is_some() {
        let low = e.to_lowercase();
        if low.contains("unable to extract") {
            return "El lector de perfiles de Instagram de yt-dlp está roto ahora mismo. Pega enlaces de publicaciones en Enlace (con cookies.txt si piden sesión).".into();
        }
        if low.contains("empty media") || low.contains("login") || low.contains("sesión") || low.contains("cookies") || low.contains("rate") {
            return "Instagram pide iniciar sesión para listar el perfil. Pega enlaces de publicaciones sueltas en Enlace.".into();
        }
        return format!("Instagram: {e}. Puedes pegar enlaces de publicaciones sueltas en Enlace.");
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

    let app = crate::host();
    let ui = AppWindow::new().map_err(|e| e.to_string())?;
    let prefs = load_prefs();

    // Size: the remembered one, never smaller than the minimum (0.5.x bug).
    if let Some((w, h)) = prefs.size {
        let (w, h) = window::clamp_size(w, h, None);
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
        for j in c.app.state::<Queue>().list() {
            if let Ok(v) = serde_json::to_value(&j) {
                c.on_event("job", v);
            }
        }
        c.suggest_from_clipboard();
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
                    c.toast("Eso no parece un enlace", true);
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
        with(move |c| match c.app.state::<Queue>().delete_file(&c.app, id as u64) {
            Ok(()) => {
                c.toast("Vídeo enviado a la papelera", false);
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
                let Some(path) = crate::pick_folder(&app, "Carpeta de descargas", start).await else { return };
                settings::update(&app, |s| s.folder = Some(path.clone()));
                later(move |c| {
                    c.render_folder();
                    c.toast(format!("Se guardará en {}", path.display()), false);
                });
            });
        })
    });
    ui.on_clear_finished(|| with(|c| c.app.state::<Queue>().clear_finished(&c.app)));
    ui.on_less({ let w = w.clone(); move || step(&w, -1) });
    ui.on_more({ let w = w.clone(); move || step(&w, 1) });
    ui.on_compress({
        let w = w.clone();
        move || {
            let Some(ui) = w() else { return };
            ui.set_compress_busy(true);
            ui.set_compress_label("Reduciendo…".into());
            ui.set_compress_status("Elegí un video. Se creará una copia MP4 más liviana; el original se conserva.".into());
            with(|c| {
                let app = c.app.clone();
                async_runtime::spawn(async move {
                    let picked = rfd::AsyncFileDialog::new()
                        .set_title("Reducir peso de un video")
                        .add_filter("Videos", &["mp4", "mkv", "mov", "webm", "avi", "m4v", "mpeg", "mpg", "wmv", "ts"])
                        .pick_file()
                        .await;
                    let result = match picked {
                        None => Ok(None),
                        Some(f) => match crate::tools::ensure(&app).await {
                            Ok(t) => crate::compression::compress(&t.ffmpeg(), f.path()).await.map(Some),
                            Err(e) => Err(e),
                        },
                    };
                    later(move |c| {
                        let Some(ui) = c.ui() else { return };
                        ui.set_compress_busy(false);
                        ui.set_compress_label("Reducir video".into());
                        match result {
                            Ok(None) => ui.set_compress_status("".into()),
                            Ok(Some(v)) => {
                                let num = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                                ui.set_compress_status(
                                    format!(
                                        "{} → {} · {}% menos. Guardado junto al original.",
                                        logic::bytes(num("originalBytes")),
                                        logic::bytes(num("outputBytes")),
                                        num("savedPercent").round()
                                    )
                                    .into(),
                                );
                                c.toast("Video liviano guardado", false);
                            }
                            Err(e) => {
                                ui.set_compress_status(e.into());
                                c.toast("No se creó una copia", true);
                            }
                        }
                    });
                });
            });
        }
    });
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
