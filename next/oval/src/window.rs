//! Native window behavior: the oval's click-through, dragging, the resize grip,
//! bringing Oval forward, and remembering the size (without the 0.5.x bug
//! that saved the minimized 160x28 size and reopened an invisible window).

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::ComponentHandle;

use crate::AppWindow;

/// Inset of the drawn oval inside the transparent window (CSS `inset: 14px`).
pub const INSET: f64 = 14.0;
pub const DEFAULT: f32 = 700.0;
pub const MIN: f32 = 460.0;

/// Is a point (window-relative, physical px) inside the ellipse?
pub fn inside_oval(px: f64, py: f64, w: f64, h: f64, scale: f64) -> bool {
    let a = w / 2.0 - INSET * scale;
    let b = h / 2.0 - INSET * scale;
    if a <= 0.0 || b <= 0.0 {
        return false;
    }
    let dx = (px - w / 2.0) / a;
    let dy = (py - h / 2.0) / b;
    dx * dx + dy * dy <= 1.0
}

/// Clamps a remembered size to something visible on this screen.
pub fn clamp_size(w: f32, h: f32, screen: Option<(f32, f32)>) -> (f32, f32) {
    let (mw, mh) = screen.unwrap_or((4096.0, 4096.0));
    let fix = |v: f32, max: f32| {
        if !v.is_finite() {
            DEFAULT
        } else {
            v.clamp(MIN, max.max(MIN))
        }
    };
    (fix(w, mw), fix(h, mh))
}

/// The icon chosen in Settings, on the window and (Windows) on the taskbar,
/// which keeps showing the executable's icon unless told otherwise.
pub fn set_icon(app: &AppWindow, round: bool) {
    apply_icon(app, round);
    // At startup the native window may not exist yet: apply once more.
    let app = app.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
        if let Some(app) = app.upgrade() {
            apply_icon(&app, round);
        }
    });
}

fn apply_icon(app: &AppWindow, round: bool) {
    app.set_round_icon(round);
    let image = if round { app.get_circle_image() } else { app.get_oval_image() };
    let Some(pixels) = image.to_rgba8() else { return };
    let rgba = pixels.as_bytes().to_vec();
    with_winit(app, |w| {
        let Ok(icon) = winit::window::Icon::from_rgba(rgba, pixels.width(), pixels.height()) else { return };
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            w.set_taskbar_icon(Some(icon.clone()));
        }
        w.set_window_icon(Some(icon));
    });
}

fn with_winit<R>(app: &AppWindow, f: impl FnOnce(&winit::window::Window) -> R) -> Option<R> {
    let mut out = None;
    app.window().with_winit_window(|w: &winit::window::Window| out = Some(f(w)));
    out
}

pub fn drag(app: &AppWindow) {
    with_winit(app, |w| w.drag_window().ok());
}

pub fn resize_grip(app: &AppWindow) {
    with_winit(app, |w| {
        w.drag_resize_window(winit::window::ResizeDirection::SouthEast).ok()
    });
}

pub fn minimize(app: &AppWindow) {
    app.window().set_minimized(true);
}

pub fn reset_size(app: &AppWindow) {
    app.window().set_size(slint::LogicalSize::new(DEFAULT, DEFAULT));
}

pub fn bring_to_front(app: &AppWindow) {
    app.window().set_minimized(false);
    let _ = app.show();
    with_winit(app, |w| {
        w.set_visible(true);
        w.focus_window();
    });
}

pub fn is_minimized(app: &AppWindow) -> bool {
    app.window().is_minimized()
}

pub fn has_focus(app: &AppWindow) -> bool {
    with_winit(app, |w| w.has_focus()).unwrap_or(false)
}

/// Current logical size, only when it is a real, usable size.
pub fn savable_size(app: &AppWindow) -> Option<(f32, f32)> {
    if is_minimized(app) {
        return None;
    }
    let s = app.window().size().to_logical(app.window().scale_factor());
    (s.width >= MIN && s.height >= MIN).then_some((s.width, s.height))
}

/// Largest size the current monitor can show (logical px).
pub fn screen_size(app: &AppWindow) -> Option<(f32, f32)> {
    with_winit(app, |w| {
        let m = w.current_monitor()?;
        let s = m.size().to_logical::<f32>(m.scale_factor());
        Some((s.width, s.height))
    })
    .flatten()
}

/// Polled ~30 times a second: lets clicks outside the ellipse fall through.
pub struct ClickThrough {
    last: Option<bool>,
}

impl ClickThrough {
    pub fn new() -> Self {
        Self { last: None }
    }

    pub fn tick(&mut self, app: &AppWindow) {
        let Some((cx, cy)) = cursor_pos() else { return };
        let decided = with_winit(app, |w| {
            let pos = w.inner_position().ok()?;
            let size = w.inner_size();
            let inside = app.get_squared() || inside_oval(
                cx - pos.x as f64,
                cy - pos.y as f64,
                size.width as f64,
                size.height as f64,
                w.scale_factor(),
            );
            if self.last != Some(inside) && w.set_cursor_hittest(inside).is_ok() {
                return Some(inside);
            }
            None
        })
        .flatten();
        if decided.is_some() {
            self.last = decided;
        }
    }
}

#[cfg(windows)]
fn cursor_pos() -> Option<(f64, f64)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x as f64, p.y as f64))
}

/// Linux: winit has no global cursor query, so the whole window stays
/// clickable there (the transparent corners do not pass clicks through).
#[cfg(not(windows))]
fn cursor_pos() -> Option<(f64, f64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipse_not_circle() {
        // A wide 1000x600 window: the oval reaches the left/right edges.
        let (w, h) = (1000.0, 600.0);
        assert!(inside_oval(30.0, 300.0, w, h, 1.0), "near the left tip is inside");
        assert!(!inside_oval(30.0, 40.0, w, h, 1.0), "corner is outside");
        assert!(inside_oval(500.0, 20.0, w, h, 1.0), "top middle is inside");
        assert!(!inside_oval(500.0, 5.0, w, h, 1.0), "inset band is outside");
        // A circle would put the left tip outside: x=30 is 470 from center > r=286.
    }

    #[test]
    fn restored_size_is_never_tiny() {
        assert_eq!(clamp_size(160.0, 28.0, Some((2560.0, 1440.0))), (MIN, MIN));
        assert_eq!(clamp_size(5000.0, 900.0, Some((2560.0, 1440.0))), (2560.0, 900.0));
        assert_eq!(clamp_size(f32::NAN, 700.0, None), (DEFAULT, 700.0));
    }
}
