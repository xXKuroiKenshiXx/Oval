//! Host for Oval's engine modules (`src/*.rs`) outside Tauri.
//!
//! The engine was written against a handful of Tauri types: `AppHandle`,
//! `Manager::state`, `Emitter::emit`, `path()` and `async_runtime`. This crate
//! provides exactly those, so Oval Next compiles the same engine files as the
//! Tauri app instead of keeping a fork. Events go to one sink that the native
//! UI subscribes to.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

/// Matches Tauri's bundle identifier so app data lands in the same folders.
pub const IDENTIFIER: &str = "io.github.xxkuroikenshixx.oval";

type Sink = Box<dyn Fn(&str, serde_json::Value) + Send + Sync>;

struct Inner {
    states: RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    sink: OnceLock<Sink>,
}

#[derive(Clone)]
pub struct AppHandle(Arc<Inner>);

impl Default for AppHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl AppHandle {
    pub fn new() -> Self {
        AppHandle(Arc::new(Inner {
            states: RwLock::new(HashMap::new()),
            sink: OnceLock::new(),
        }))
    }

    /// Installs the event sink (once). Events emitted before it are dropped.
    pub fn on_event(&self, f: impl Fn(&str, serde_json::Value) + Send + Sync + 'static) {
        let _ = self.0.sink.set(Box::new(f));
    }
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Borrowed managed state, like `tauri::State`.
pub struct State<'a, T: Send + Sync + 'static>(Arc<T>, PhantomData<&'a ()>);

impl<T: Send + Sync + 'static> std::ops::Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

pub struct PathResolver;

fn dir(base: Option<PathBuf>) -> Result<PathBuf, Error> {
    base.map(|b| b.join(IDENTIFIER))
        .ok_or_else(|| Error("no home folder".into()))
}

impl PathResolver {
    pub fn app_data_dir(&self) -> Result<PathBuf, Error> {
        dir(dirs::data_dir())
    }
    pub fn app_config_dir(&self) -> Result<PathBuf, Error> {
        dir(dirs::config_dir())
    }
    pub fn app_cache_dir(&self) -> Result<PathBuf, Error> {
        dir(dirs::cache_dir())
    }
    pub fn app_local_data_dir(&self) -> Result<PathBuf, Error> {
        dir(dirs::data_local_dir())
    }
    pub fn document_dir(&self) -> Result<PathBuf, Error> {
        dirs::document_dir().ok_or_else(|| Error("no documents folder".into()))
    }
}

pub trait Manager {
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T>;
    fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'_, T>>;
    fn manage<T: Send + Sync + 'static>(&self, value: T) -> bool;
    fn path(&self) -> &PathResolver;
}

impl Manager for AppHandle {
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T> {
        self.try_state()
            .unwrap_or_else(|| panic!("state not managed: {}", std::any::type_name::<T>()))
    }

    fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'_, T>> {
        let any = self.0.states.read().unwrap().get(&TypeId::of::<T>())?.clone();
        Some(State(any.downcast::<T>().ok()?, PhantomData))
    }

    fn manage<T: Send + Sync + 'static>(&self, value: T) -> bool {
        let mut map = self.0.states.write().unwrap();
        if map.contains_key(&TypeId::of::<T>()) {
            return false;
        }
        map.insert(TypeId::of::<T>(), Arc::new(value));
        true
    }

    fn path(&self) -> &PathResolver {
        &PathResolver
    }
}

pub trait Emitter {
    fn emit<S: serde::Serialize + Clone>(&self, event: &str, payload: S) -> Result<(), Error>;
}

impl Emitter for AppHandle {
    fn emit<S: serde::Serialize + Clone>(&self, event: &str, payload: S) -> Result<(), Error> {
        let value = serde_json::to_value(payload).map_err(|e| Error(e.to_string()))?;
        if let Some(sink) = self.0.sink.get() {
            sink(event, value);
        }
        Ok(())
    }
}

pub mod async_runtime {
    use std::future::Future;
    use std::sync::OnceLock;
    use tokio::runtime::Runtime;

    pub use tokio::task::JoinHandle;

    /// One multi-threaded runtime for the whole app, like Tauri's.
    pub fn runtime() -> &'static Runtime {
        static RT: OnceLock<Runtime> = OnceLock::new();
        RT.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .thread_name("oval-rt")
                .build()
                .expect("tokio runtime")
        })
    }

    pub fn spawn<F>(f: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        runtime().spawn(f)
    }

    pub fn block_on<F: Future>(f: F) -> F::Output {
        runtime().block_on(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn state_and_emit_round_trip() {
        let app = AppHandle::new();
        assert!(app.manage(Mutex::new(5u32)));
        assert!(!app.manage(Mutex::new(6u32)), "second manage is refused, like Tauri");
        *app.state::<Mutex<u32>>().lock().unwrap() += 1;
        assert_eq!(*app.state::<Mutex<u32>>().lock().unwrap(), 6);

        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        app.on_event(move |e, v| g.lock().unwrap().push((e.to_string(), v)));
        app.emit("job", serde_json::json!({"id": 1})).unwrap();
        assert_eq!(got.lock().unwrap()[0].0, "job");
    }

    #[test]
    fn paths_use_tauri_identifier() {
        let p = AppHandle::new().path().app_cache_dir().unwrap();
        assert!(p.ends_with(IDENTIFIER));
    }
}
