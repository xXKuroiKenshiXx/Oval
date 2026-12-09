//! Single instance and the oval:// link.
//!
//! The first Oval listens on a loopback port; a second start connects, says
//! "show", and exits. The browser extension opens oval:// only to start Oval
//! (it then talks to the bridge), so the link payload needs no handling.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::time::Duration;

/// Not one of the bridge ports (17177/27177/37177).
const PORT: u16 = 17179;
const HELLO: &[u8] = b"oval-show\n";

pub struct Guard(pub TcpListener);

pub fn acquire(_args: &[String]) -> Option<Guard> {
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT);
    // A separate settings folder is a separate Oval (tests, a second profile):
    // it neither hands over to the running one nor takes the oval:// link.
    if std::env::var_os("OVAL_CONFIG_DIR").is_some() {
        return Some(Guard(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?));
    }
    // Started by an update: the old Oval is still closing, so wait for the
    // port instead of handing over to it.
    if std::env::var_os("OVAL_UPDATED").is_some() {
        for _ in 0..50 {
            if let Ok(l) = TcpListener::bind(addr) {
                register_link();
                return Some(Guard(l));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    match TcpListener::bind(addr) {
        Ok(l) => {
            register_link();
            Some(Guard(l))
        }
        Err(_) => {
            // Someone holds the port: if it is Oval, ask it to come forward.
            if let Ok(mut s) = TcpStream::connect_timeout(&addr.into(), Duration::from_millis(500)) {
                let _ = s.write_all(HELLO);
                let mut ok = [0u8; 2];
                let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
                if s.read_exact(&mut ok).is_ok() && &ok == b"ok" {
                    return None;
                }
            }
            // Something else owns the port: run anyway, without single-instance.
            register_link();
            Some(Guard(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?))
        }
    }
}

/// Calls `show` whenever another start asks this one to come forward.
pub fn serve(guard: Guard, show: impl Fn() + Send + 'static) {
    std::thread::Builder::new()
        .name("oval-instance".into())
        .spawn(move || {
            for stream in guard.0.incoming().flatten() {
                let mut s = stream;
                let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
                let mut buf = [0u8; 10];
                if s.read_exact(&mut buf).is_ok() && buf == HELLO {
                    let _ = s.write_all(b"ok");
                    show();
                }
            }
        })
        .ok();
}

/// Registers oval:// for this copy of Oval on every start, so it follows moves
/// (installed or portable), like the Tauri app did.
fn register_link() {
    let Ok(exe) = std::env::current_exe() else { return };
    #[cfg(windows)]
    win::register(&exe);
    #[cfg(target_os = "linux")]
    linux::register(&exe);
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = exe;
}

#[cfg(windows)]
mod win {
    use std::path::Path;
    use windows_sys::Win32::System::Registry::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn set(key: &str, name: Option<&str>, value: &str) {
        unsafe {
            let mut h: HKEY = std::ptr::null_mut();
            let k = wide(key);
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                k.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut h,
                std::ptr::null_mut(),
            ) != 0
            {
                return;
            }
            let n = name.map(wide);
            let v = wide(value);
            RegSetValueExW(
                h,
                n.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
                0,
                REG_SZ,
                v.as_ptr() as *const u8,
                (v.len() * 2) as u32,
            );
            RegCloseKey(h);
        }
    }

    pub fn register(exe: &Path) {
        let exe = exe.display().to_string();
        set(r"Software\Classes\oval", None, "URL:oval");
        set(r"Software\Classes\oval", Some("URL Protocol"), "");
        set(r"Software\Classes\oval\DefaultIcon", None, &format!("\"{exe}\",0"));
        set(
            r"Software\Classes\oval\shell\open\command",
            None,
            &format!("\"{exe}\" \"%1\""),
        );
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;

    pub fn register(exe: &Path) {
        // AppImage: the stable path is $APPIMAGE, not the mounted binary.
        let exe = std::env::var("APPIMAGE").map(Into::into).unwrap_or(exe.to_path_buf());
        let Some(dir) = dirs::data_dir().map(|d| d.join("applications")) else { return };
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("oval-handler.desktop");
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Oval\nExec=\"{}\" %u\nNoDisplay=true\nMimeType=x-scheme-handler/oval;\n",
            exe.display()
        );
        if std::fs::read_to_string(&file).ok().as_deref() != Some(body.as_str()) {
            let _ = std::fs::write(&file, body);
            let _ = std::process::Command::new("xdg-mime")
                .args(["default", "oval-handler.desktop", "x-scheme-handler/oval"])
                .status();
        }
    }
}
