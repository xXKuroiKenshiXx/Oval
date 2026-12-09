//! Interface language: Spanish or English. Each text keeps both versions side
//! by side (`tl!`, and `lf!` for formatted ones), so none can go missing.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// `setting` is "es", "en" or "auto" (follow the system).
#[allow(dead_code)] // the Tauri app stays in Spanish
pub fn apply(setting: &str) {
    let english = match setting {
        "es" => false,
        "en" => true,
        _ => !system_is_spanish(),
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

#[cfg(windows)]
fn system_is_spanish() -> bool {
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: no arguments, returns a language identifier.
    let id = unsafe { GetUserDefaultUILanguage() };
    id & 0x3ff == 0x0a // LANG_SPANISH
}

#[cfg(not(windows))]
fn system_is_spanish() -> bool {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .is_some_and(|v| v.starts_with("es"))
}

/// The text in the current language: `tl!("Cancelar", "Cancel")`.
macro_rules! tl {
    ($es:expr, $en:expr) => {
        if $crate::i18n::en() {
            $en
        } else {
            $es
        }
    };
}

/// `format!` in the current language.
macro_rules! lf {
    ($es:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::en() {
            format!($en $(, $arg)*)
        } else {
            format!($es $(, $arg)*)
        }
    };
}
