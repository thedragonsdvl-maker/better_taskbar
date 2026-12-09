//! Turns Wi-Fi and Bluetooth on and off. The calls can be slow, so they run on another thread.
use crate::MSG_RADIO;
use serde_json::{json, Value};
use std::sync::Mutex;
use windows::Devices::Radios::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub static STATE: Mutex<Option<Value>> = Mutex::new(None);

fn all() -> windows::core::Result<Vec<Radio>> {
    Ok(Radio::GetRadiosAsync()?.get()?.into_iter().collect())
}

fn read() -> windows::core::Result<Value> {
    let (mut wifi, mut bt) = (None, None);
    for r in all()? {
        let on = r.State()? == RadioState::On;
        match r.Kind()? {
            RadioKind::WiFi => wifi = Some(on),
            RadioKind::Bluetooth => bt = Some(on),
            _ => {}
        }
    }
    Ok(json!({"wifi": wifi, "bluetooth": bt}))
}

fn set(kind: RadioKind, on: bool) -> windows::core::Result<()> {
    Radio::RequestAccessAsync()?.get()?;
    for r in all()? {
        if r.Kind()? == kind {
            let s = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.get()?;
            if s != RadioAccessStatus::Allowed {
                crate::log(format!("radio: access denied ({})", s.0));
            }
        }
    }
    Ok(())
}

/// Optionally changes a radio, then sends the real state to the panel.
pub fn update(hwnd: HWND, change: Option<(&str, bool)>) {
    let h = hwnd.0 as isize;
    let change = change.map(|(k, on)| (if k == "wifi" { RadioKind::WiFi } else { RadioKind::Bluetooth }, on));
    std::thread::spawn(move || unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        if let Some((k, on)) = change {
            if let Err(e) = set(k, on) {
                crate::log(format!("radio: {e}"));
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        match read() {
            Ok(v) => {
                *STATE.lock().unwrap() = Some(v);
                let _ = PostMessageW(Some(HWND(h as _)), MSG_RADIO, WPARAM(0), LPARAM(0));
            }
            Err(e) => crate::log(format!("radio: {e}")),
        }
    });
}
