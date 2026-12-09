//! The link to Windows: original taskbar, open windows, system status.
use serde_json::{json, Value};
use std::collections::HashMap;
use windows::core::*;
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Media::Audio::{Endpoints::IAudioEndpointVolume, *};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok() }
}

/// The taskbars of all displays, the main one first.
pub fn taskbars() -> Vec<HWND> {
    let mut v: Vec<HWND> = taskbar().into_iter().collect();
    let mut last = None;
    unsafe {
        while let Ok(h) = FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) {
            v.push(h);
            last = Some(h);
        }
    }
    v
}

/// Makes the Windows taskbars invisible. They stay in place, so the reserved screen area does not change.
pub fn hide_taskbars(all: bool) {
    let main = taskbar();
    for h in taskbars() {
        fade(h, all || Some(h) == main);
    }
}

pub fn show_taskbar() {
    for h in taskbars() {
        fade(h, false);
    }
}

fn fade(h: HWND, hide: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED.0 as isize;
        if hide {
            if ex & layered == 0 {
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex | layered);
            }
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        } else if ex & layered != 0 {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !layered);
        }
    }
}

/// The guard process: however the app dies, the Windows taskbar comes back.
pub fn guard(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
        }
    }
    show_taskbar();
}

pub fn chord(keys: &[VIRTUAL_KEY]) {
    let ev = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                ..Default::default()
            },
        },
    };
    let mut v: Vec<INPUT> = keys.iter().map(|k| ev(*k, false)).collect();
    v.extend(keys.iter().rev().map(|k| ev(*k, true)));
    unsafe { SendInput(&v, size_of::<INPUT>() as i32) };
}

pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL);
    }
}

#[derive(Clone, Debug)]
pub struct Win {
    pub hwnd: isize,
    pub aumid: String,
    pub exe: String,
}

unsafe fn describe(h: HWND) -> Win {
    let mut aumid = String::new();
    if let Ok(ps) = SHGetPropertyStoreForWindow::<IPropertyStore>(h) {
        if let Ok(v) = ps.GetValue(&PKEY_AppUserModel_ID) {
            aumid = v.to_string();
        }
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    let mut exe = String::new();
    if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() {
            exe = String::from_utf16_lossy(&b[..n as usize]);
        }
        // Store apps (such as WhatsApp) carry their identity on the process, not on the window
        if aumid.is_empty() {
            let mut n = b.len() as u32;
            if GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr()))) == ERROR_SUCCESS && n > 1 {
                aumid = String::from_utf16_lossy(&b[..n as usize - 1]);
            }
        }
        let _ = CloseHandle(p);
    }
    Win {
        hwnd: h.0 as isize,
        aumid,
        exe,
    }
}

pub fn cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as _, 4);
    }
    c != 0
}

/// The windows that would normally appear on the taskbar.
pub fn windows(cache: &mut HashMap<isize, Win>) -> Vec<Win> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<HWND>);
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let owned = GetWindow(h, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false);
            let app = ex & WS_EX_APPWINDOW.0 != 0;
            let skip = ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0;
            if (app || (!owned && !skip)) && !cloaked(h) {
                v.push(h);
            }
        }
        true.into()
    }
    let mut v: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
        cache.retain(|k, _| v.iter().any(|h| h.0 as isize == *k));
        let mut out: Vec<Win> = v
            .iter()
            .map(|h| cache.entry(h.0 as isize).or_insert_with(|| describe(*h)).clone())
            .filter(|w| !w.exe.to_lowercase().ends_with("\\textinputhost.exe"))
            .collect();
        out.sort_by_key(|w| w.hwnd);
        out
    }
}

/// The processes behind some windows, leaving out the ones Windows itself depends on.
pub fn processes(wins: &[isize]) -> Vec<u32> {
    // Store apps are drawn inside a shared host window; the app itself owns a child of it
    unsafe extern "system" fn child(h: HWND, l: LPARAM) -> BOOL {
        let (host, found) = &mut *(l.0 as *mut (u32, u32));
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != 0 && pid != *host {
            *found = pid;
        }
        (*found == 0).into()
    }
    let mut out = vec![];
    for w in wins {
        unsafe {
            let h = HWND(*w as _);
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let exe = describe(h).exe.to_lowercase();
            let exe = exe.rsplit('\\').next().unwrap_or_default();
            if exe == "applicationframehost.exe" {
                let mut s = (pid, 0u32);
                let _ = EnumChildWindows(Some(h), Some(child), LPARAM(&mut s as *mut _ as isize));
                pid = s.1;
            } else if exe == "explorer.exe" {
                // File Explorer shares its process with the desktop and the taskbar
                pid = 0;
            }
            if pid != 0 && pid != std::process::id() && !out.contains(&pid) {
                out.push(pid);
            }
        }
    }
    out
}

/// Stops an app at once, like Task Manager does. Unsaved work is lost.
pub fn end_task(wins: &[isize]) {
    for pid in processes(wins) {
        unsafe {
            let r = OpenProcess(PROCESS_TERMINATE, false, pid).and_then(|p| {
                let r = TerminateProcess(p, 1);
                let _ = CloseHandle(p);
                r
            });
            if let Err(e) = r {
                crate::log(format!("end task: {e}"));
            }
        }
    }
}

pub fn activate(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}

fn volume() -> Option<(bool, u32)> {
    let v = endpoint()?;
    unsafe { Some((v.GetMute().ok()?.as_bool(), (v.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32)) }
}

pub fn set_volume(pct: u32) {
    if let Some(v) = endpoint() {
        unsafe {
            let _ = v.SetMasterVolumeLevelScalar(pct.min(100) as f32 / 100.0, std::ptr::null());
            let _ = v.SetMute(false, std::ptr::null());
        }
    }
}

pub fn set_mute(on: bool) {
    if let Some(v) = endpoint() {
        unsafe {
            let _ = v.SetMute(on, std::ptr::null());
        }
    }
}

/// Brightness of the built-in screen; `None` on PCs without one.
fn lcd(set: Option<u8>) -> Option<u8> {
    unsafe {
        let h = CreateFileW(w!("\\\\.\\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let mut n = 0;
        let r = if let Some(v) = set {
            let b = [3u8, v, v]; // plugged in and on battery
            DeviceIoControl(h, 0x23049C, Some(b.as_ptr() as _), 3, None, 0, Some(&mut n), None).ok().map(|_| v)
        } else {
            let mut b = [0u8; 3];
            let ok = DeviceIoControl(h, 0x230498, None, 0, Some(b.as_mut_ptr() as _), 3, Some(&mut n), None).is_ok() && n >= 3;
            ok.then(|| if b[0] == 2 { b[2] } else { b[1] })
        };
        let _ = CloseHandle(h);
        r
    }
}

pub fn set_brightness(pct: u32) {
    lcd(Some(pct.min(100) as u8));
}

pub fn status() -> Value {
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe {
        let _ = GetSystemPowerStatus(&mut p);
    }
    let bat = (p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100).then_some(p.BatteryLifePercent);
    let net = NetworkInformation::GetInternetConnectionProfile().ok();
    let wifi = net.as_ref().and_then(|n| n.IsWlanConnectionProfile().ok()).unwrap_or(false);
    let bars = net.as_ref().and_then(|n| n.GetSignalBars().ok()).and_then(|b| b.Value().ok());
    let name = net.as_ref().and_then(|n| n.ProfileName().ok()).map(|n| n.to_string()).unwrap_or_default();
    let (mute, vol) = volume().unwrap_or((true, 0));
    json!({"battery": bat, "charging": p.ACLineStatus == 1, "online": net.is_some(), "wifi": wifi, "bars": bars, "mute": mute, "vol": vol, "bright": lcd(None), "net": name})
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("BlurDesk");

pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            // a stable copy, so autostart keeps working if the original file is moved
            let exe = crate::data_dir().join("BlurDesk.exe");
            if let Ok(cur) = std::env::current_exe() {
                if cur != exe {
                    if let Err(e) = std::fs::copy(cur, &exe) {
                        crate::log(format!("start with Windows: {e}"));
                    }
                }
            }
            let v: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(v.as_ptr() as _), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        }
    }
}
