// Oval Next proof of concept (Slint): circular transparent window,
// click-through outside the ellipse, drag, SE resize grip, double-click reset.

use slint::winit_030::{winit, WinitWindowAccessor};
use std::time::{Duration, Instant};

slint::include_modules!();

const DEFAULT: f32 = 700.0;
const INSET: f64 = 14.0;

fn main() -> Result<(), slint::PlatformError> {
    let t0 = Instant::now();
    slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|a| a.with_transparent(true).with_decorations(false))
        .select()?;

    let app = AppWindow::new()?;
    let w = app.as_weak();

    app.on_drag({
        let w = w.clone();
        move || {
            if let Some(a) = w.upgrade() {
                a.window().with_winit_window(|win: &winit::window::Window| {
                    let _ = win.drag_window();
                });
            }
        }
    });
    app.on_resize_grip({
        let w = w.clone();
        move || {
            if let Some(a) = w.upgrade() {
                a.window().with_winit_window(|win: &winit::window::Window| {
                    let _ = win.drag_resize_window(winit::window::ResizeDirection::SouthEast);
                });
            }
        }
    });
    app.on_reset_size({
        let w = w.clone();
        move || {
            if let Some(a) = w.upgrade() {
                a.window().set_size(slint::LogicalSize::new(DEFAULT, DEFAULT));
            }
        }
    });
    app.on_minimize({
        let w = w.clone();
        move || {
            if let Some(a) = w.upgrade() {
                a.window().set_minimized(true);
            }
        }
    });
    app.on_close(|| {
        let _ = slint::quit_event_loop();
    });

    // Click-through: poll the global cursor and let clicks pass outside the ellipse.
    let hit = slint::Timer::default();
    hit.start(slint::TimerMode::Repeated, Duration::from_millis(30), {
        let w = w.clone();
        let mut last: Option<bool> = None;
        move || {
            let Some(a) = w.upgrade() else { return };
            let Some((cx, cy)) = cursor_pos() else { return };
            a.window().with_winit_window(|win: &winit::window::Window| {
                let Ok(pos) = win.inner_position() else { return };
                let size = win.inner_size();
                let scale = win.scale_factor();
                let inset = INSET * scale;
                let d = (size.width.min(size.height) as f64) - 2.0 * inset;
                let r = d / 2.0;
                let ox = pos.x as f64 + size.width as f64 / 2.0;
                let oy = pos.y as f64 + size.height as f64 / 2.0;
                let (dx, dy) = (cx - ox, cy - oy);
                let inside = dx * dx + dy * dy <= r * r;
                if last != Some(inside) {
                    let _ = win.set_cursor_hittest(inside);
                    last = Some(inside);
                }
            });
        }
    });

    // Report time to first frame for the benchmark.
    let first = slint::Timer::default();
    first.start(slint::TimerMode::SingleShot, Duration::ZERO, move || {
        if std::env::var_os("OVAL_POC_TIMING").is_some() {
            eprintln!("first_frame_ms={}", t0.elapsed().as_millis());
        }
    });

    app.run()
}

#[cfg(windows)]
fn cursor_pos() -> Option<(f64, f64)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then(|| (p.x as f64, p.y as f64))
}

#[cfg(not(windows))]
fn cursor_pos() -> Option<(f64, f64)> {
    None // Linux: X11 XQueryPointer / Wayland input region, to be done in the real app.
}
