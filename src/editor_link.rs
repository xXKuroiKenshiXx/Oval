//! Sending finished files to an open Open Definitive Video Editor.
//!
//! While the editor runs it records a loopback port and a fresh token in `link.json` (per-user data
//! directory) and accepts a few commands there: import a file, open it as the source and edit it
//! into the sequence, or import a caption file. Oval reads that record, so nothing needs setting up
//! and nothing happens when the editor is closed.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where a file goes in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The project's media bin.
    Project,
    /// The open sequence, at the playhead.
    Timeline,
}

impl Target {
    /// `"project"` or `"timeline"`, as the extension sends it.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "project" => Some(Self::Project),
            "timeline" => Some(Self::Timeline),
            _ => None,
        }
    }
}

/// What the file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A video, audio file or picture.
    Media,
    /// An SRT or WebVTT file, imported as a caption track of the open sequence.
    Captions,
}

const PROTOCOL: u64 = 1;
const CONNECT: Duration = Duration::from_millis(500);
const IMPORT: Duration = Duration::from_secs(60);

struct Link {
    port: u16,
    token: String,
}

/// Where the editor may have written its link. It was first `OpenEditor`; the editor now uses its
/// product name, so both are looked at and the most recently written one wins.
fn link_file() -> Option<PathBuf> {
    if let Some(file) = std::env::var_os("OPENEDITOR_LINK_FILE") {
        return Some(PathBuf::from(file));
    }
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?
    };
    newest(["Open Definitive Video Editor", "OpenEditor"].map(|dir| base.join(dir).join("link.json")))
}

/// The existing file written last; the first candidate when none exists.
fn newest(candidates: [PathBuf; 2]) -> Option<PathBuf> {
    let stamp = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let [first, second] = candidates;
    match (stamp(&first), stamp(&second)) {
        (Some(a), Some(b)) if b > a => Some(second),
        (None, Some(_)) => Some(second),
        _ => Some(first),
    }
}

fn read_link() -> Option<Link> {
    let record: Value = serde_json::from_slice(&std::fs::read(link_file()?).ok()?).ok()?;
    (record.get("protocol")?.as_u64()? == PROTOCOL).then_some(())?;
    Some(Link {
        port: u16::try_from(record.get("port")?.as_u64()?).ok()?,
        token: record.get("token")?.as_str()?.to_string(),
    })
}

/// One authenticated connection: a JSON request per line, a JSON answer per line.
struct Conn {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    next: u64,
}

impl Conn {
    fn open(link: &Link, timeout: Duration) -> Result<Self, String> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, link.port));
        let stream = TcpStream::connect_timeout(&addr, CONNECT).map_err(|e| e.to_string())?;
        stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
        stream.set_write_timeout(Some(CONNECT)).map_err(|e| e.to_string())?;
        let mut conn = Self {
            reader: BufReader::new(stream.try_clone().map_err(|e| e.to_string())?),
            writer: stream,
            next: 0,
        };
        conn.call("auth", json!({ "token": link.token }))?;
        Ok(conn)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let line = json!({ "id": self.next, "method": method, "params": params });
        writeln!(self.writer, "{line}").map_err(|e| e.to_string())?;
        let mut answer = String::new();
        self.reader.read_line(&mut answer).map_err(|e| e.to_string())?;
        let answer: Value = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
        if answer.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(answer.get("result").cloned().unwrap_or(Value::Null))
        } else {
            Err(answer.get("error").and_then(Value::as_str).unwrap_or("error").to_string())
        }
    }

    fn command(&mut self, command: &str, params: Value) -> Result<Value, String> {
        self.call("engine.execute", json!({ "command": command, "params": params }))
    }
}

/// Whether an editor is open and answering, found without asking the user anything.
pub fn available() -> bool {
    read_link().is_some_and(|link| Conn::open(&link, CONNECT).and_then(|mut c| c.call("link.hello", json!({}))).is_ok())
}

/// Sends `path` to the open editor. The `Ok` text says what happened, in the app's language.
pub fn send(path: &Path, kind: Kind, target: Target) -> Result<String, String> {
    let not_open = || tl!("Open Definitive Video Editor no está abierto", "Open Definitive Video Editor is not open").to_string();
    let link = read_link().ok_or_else(not_open)?;
    let mut conn = Conn::open(&link, IMPORT).map_err(|_| not_open())?;
    let file = path.display().to_string();
    match kind {
        Kind::Captions => {
            conn.command("captions.import", json!({ "path": file }))
                .map_err(|e| lf!("El editor no pudo importar los subtítulos: {e}", "The editor could not import the captions: {e}"))?;
            Ok(tl!("Subtítulos enviados al editor", "Captions sent to the editor").to_string())
        }
        Kind::Media => {
            let done = conn
                .command("file.import", json!({ "paths": [file] }))
                .map_err(|e| lf!("El editor no pudo importar el archivo: {e}", "The editor could not import the file: {e}"))?;
            let item = done
                .get("items")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .and_then(Value::as_u64);
            let Some(item) = item else {
                let why = done
                    .get("errors")
                    .and_then(Value::as_array)
                    .and_then(|errors| errors.first())
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                return Err(lf!("El editor no pudo importar el archivo: {why}", "The editor could not import the file: {why}"));
            };
            if target == Target::Project {
                return Ok(tl!("Enviado al proyecto del editor", "Sent to the editor's project").to_string());
            }
            conn.command("source.open", json!({ "item": item, "focus": false }))
                .and_then(|_| conn.command("source.insert", json!({})))
                .map_err(|e| lf!("Se importó, pero no se pudo colocar en la línea de tiempo: {e}", "Imported, but it could not be placed on the timeline: {e}"))?;
            Ok(tl!("Enviado a la línea de tiempo del editor", "Sent to the editor's timeline").to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn targets_parse_as_the_extension_sends_them() {
        assert_eq!(Target::parse("project"), Some(Target::Project));
        assert_eq!(Target::parse("timeline"), Some(Target::Timeline));
        assert_eq!(Target::parse("other"), None);
    }

    /// A stand-in editor that answers each line the way the real link does.
    fn editor(replies: Vec<Value>) -> (u16, std::thread::JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut seen = Vec::new();
            for reply in replies {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                let mut answer = json!({ "id": request["id"], "ok": true, "result": reply });
                if reply.get("error").is_some() {
                    answer = json!({ "id": request["id"], "ok": false, "error": reply["error"] });
                }
                writeln!(writer, "{answer}").unwrap();
                seen.push(request);
            }
            seen
        });
        (port, handle)
    }

    #[test]
    fn a_timeline_send_imports_opens_and_inserts_in_order() {
        let (port, handle) = editor(vec![json!({ "authenticated": true }), json!({ "items": [7], "errors": [] }), Value::Null, Value::Null]);
        let link = Link { port, token: "t".into() };
        let mut conn = Conn::open(&link, Duration::from_secs(5)).unwrap();
        let done = conn.command("file.import", json!({ "paths": ["a.mp4"] })).unwrap();
        assert_eq!(done["items"][0], 7);
        conn.command("source.open", json!({ "item": 7, "focus": false })).unwrap();
        conn.command("source.insert", json!({})).unwrap();
        let seen = handle.join().unwrap();
        let commands: Vec<_> = seen.iter().map(|r| r["params"]["command"].as_str().unwrap_or(r["method"].as_str().unwrap()).to_string()).collect();
        assert_eq!(commands, ["auth", "file.import", "source.open", "source.insert"]);
        assert_eq!(seen[0]["params"]["token"], "t");
    }

    /// Against a real editor: `OPENEDITOR_LINK_FILE` names its link, `OVAL_LINK_CLIP` a video and
    /// `OVAL_LINK_SRT` a caption file. Run with `cargo test -- --ignored real_editor`.
    #[test]
    #[ignore = "needs a running Open Definitive Video Editor with a sequence open"]
    fn real_editor_takes_a_clip_and_captions() {
        assert!(available(), "no editor answers on OPENEDITOR_LINK_FILE");
        let clip = std::env::var("OVAL_LINK_CLIP").unwrap();
        let srt = std::env::var("OVAL_LINK_SRT").unwrap();
        println!("{}", send(Path::new(&clip), Kind::Media, Target::Project).unwrap());
        println!("{}", send(Path::new(&clip), Kind::Media, Target::Timeline).unwrap());
        println!("{}", send(Path::new(&srt), Kind::Captions, Target::Project).unwrap());
    }

    /// Read-only: finds an open editor through its default link file and says hello.
    #[test]
    #[ignore = "needs a running Open Definitive Video Editor"]
    fn open_editor_is_found_at_its_default_link() {
        assert!(available(), "no editor answered at the default link location");
    }

    #[test]
    fn the_link_written_last_wins_between_the_old_and_new_folder() {
        let dir = std::env::temp_dir().join(format!("oval-link-{}", std::process::id()));
        let (new, old) = (dir.join("new.json"), dir.join("old.json"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&old, "{}").unwrap();
        assert_eq!(newest([new.clone(), old.clone()]), Some(old.clone()), "only the old one exists");
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(&new, "{}").unwrap();
        assert_eq!(newest([new.clone(), old.clone()]), Some(new), "the newer one wins");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_refusal_from_the_editor_is_returned_as_the_error() {
        let (port, _handle) = editor(vec![json!({ "authenticated": true }), json!({ "error": "no sequence" })]);
        let mut conn = Conn::open(&Link { port, token: "t".into() }, Duration::from_secs(5)).unwrap();
        assert_eq!(conn.command("captions.import", json!({})).unwrap_err(), "no sequence");
    }
}
