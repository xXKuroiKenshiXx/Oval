//! Thumbnails on demand: fetched and decoded off the UI thread, shrunk to the
//! size they are drawn at, and kept in a bounded cache so a channel with
//! thousands of videos never holds thousands of images.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tokio::sync::Semaphore;

/// Decoded thumbnails kept in memory. At 320x180 RGBA that is ~230 KB each,
/// so the cap is ~55 MB in the worst case.
const CAP: usize = 240;
/// Largest side stored; tiles are drawn at ~170x96 logical px.
const MAX_W: u32 = 320;
const MAX_H: u32 = 180;
/// Downloads refuse anything bigger than this.
const MAX_BYTES: usize = 4 * 1024 * 1024;

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

#[derive(Default)]
struct Cache {
    images: HashMap<String, Image>,
    order: VecDeque<String>,
    pending: HashSet<String>,
    failed: HashSet<String>,
}

/// The cached image, if any. Never blocks.
pub fn get(url: &str) -> Option<Image> {
    CACHE.with(|c| c.borrow().images.get(url).cloned())
}

pub fn failed(url: &str) -> bool {
    CACHE.with(|c| c.borrow().failed.contains(url))
}

/// Starts loading `url` unless it is cached, loading or failed. `done` runs on
/// the UI thread when the image is ready (or failed).
pub fn request(url: &str, done: fn(&str)) {
    if url.is_empty() {
        return;
    }
    let start = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.images.contains_key(url) || c.pending.contains(url) || c.failed.contains(url) {
            return false;
        }
        c.pending.insert(url.to_string());
        true
    });
    if !start {
        return;
    }
    let url = url.to_string();
    tauri::async_runtime::spawn(async move {
        let decoded = fetch(&url).await;
        let _ = slint::invoke_from_event_loop(move || {
            CACHE.with(|c| {
                let mut c = c.borrow_mut();
                c.pending.remove(&url);
                match decoded {
                    Some(buf) => {
                        c.images.insert(url.clone(), Image::from_rgba8(buf));
                        c.order.push_back(url.clone());
                        while c.order.len() > CAP {
                            if let Some(old) = c.order.pop_front() {
                                c.images.remove(&old);
                            }
                        }
                    }
                    None => {
                        c.failed.insert(url.clone());
                    }
                }
            });
            done(&url);
        });
    });
}

/// Forgets everything (a new channel was loaded).
pub fn trim_to(keep: &HashSet<String>) {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.images.retain(|k, _| keep.contains(k));
        c.order.retain(|k| keep.contains(k));
    });
}

fn limiter() -> &'static Arc<Semaphore> {
    static S: std::sync::OnceLock<Arc<Semaphore>> = std::sync::OnceLock::new();
    S.get_or_init(|| Arc::new(Semaphore::new(6)))
}

fn client() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Oval")
            .build()
            .unwrap_or_default()
    })
}

async fn fetch(url: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let _permit = limiter().acquire().await.ok()?;
    let bytes = if url.starts_with("http://") || url.starts_with("https://") {
        let mut resp = client().get(url).send().await.ok()?.error_for_status().ok()?;
        if resp.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
            return None;
        }
        let mut buf = Vec::new();
        while let Some(chunk) = resp.chunk().await.ok()? {
            buf.extend_from_slice(&chunk);
            if buf.len() > MAX_BYTES {
                return None;
            }
        }
        buf
    } else {
        let p = url.strip_prefix("file://").unwrap_or(url);
        let meta = tokio::fs::metadata(p).await.ok()?;
        if meta.len() as usize > MAX_BYTES {
            return None;
        }
        tokio::fs::read(p).await.ok()?
    };
    tokio::task::spawn_blocking(move || decode(&bytes)).await.ok()?
}

fn decode(bytes: &[u8]) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > MAX_W || img.height() > MAX_H {
        img.thumbnail(MAX_W, MAX_H)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_images_are_shrunk() {
        let mut png = Vec::new();
        image::RgbaImage::new(1280, 720)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let buf = decode(&png).unwrap();
        assert_eq!((buf.width(), buf.height()), (320, 180));
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(decode(b"not an image").is_none());
    }
}
