//! One bar per display. The panels exist once and move to the display they are opened from.
use crate::{blur, fit, log, sys, v2, App, BAR, DRAWER, QUICK, SEARCH, SETTINGS, T_HIDE};
use serde_json::{json, Value};
use std::cell::Cell;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Screen {
    pub mon: RECT,
    pub bar_h: i32,
    /// when any of these change, the app restarts with the new layout
    pub key: (RECT, RECT, u32),
}

impl Screen {
    pub fn dpi(&self) -> i32 {
        self.key.2 as i32
    }

    /// Size of the area above the bar.
    pub fn size(&self) -> (i32, i32) {
        (self.mon.right - self.mon.left, self.mon.bottom - self.mon.top - self.bar_h)
    }
}

pub struct Mon {
    pub screen: Screen,
    pub bar: HWND,
    pub bar_bg: blur::Backdrop,
    pub panel_bg: blur::Backdrop,
    /// centre of the bar buttons (apps, search)
    pub buttons: Cell<(i32, i32)>,
    pub hidden: Cell<bool>,
    /// the full screen window on this display, or 0
    full: Cell<isize>,
}

impl Mon {
    pub fn new(screen: Screen, bar: HWND, bar_bg: blur::Backdrop, panel_bg: blur::Backdrop) -> Mon {
        let (w, h) = (screen.mon.right - screen.mon.left, screen.bar_h);
        Mon { screen, bar, bar_bg, panel_bg, buttons: Cell::new((w / 2 - h, w / 2 - 2 * h)), hidden: Cell::new(true), full: Cell::new(0) }
    }
}

/// All displays, the primary one first.
pub unsafe fn screens() -> Vec<Screen> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        (*(l.0 as *mut Vec<HMONITOR>)).push(m);
        true.into()
    }
    let mut all: Vec<HMONITOR> = vec![];
    let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut all as *mut _ as isize));
    let first = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
    all.retain(|m| *m != first);
    all.insert(0, first);
    let mut out: Vec<Screen> = all
        .into_iter()
        .filter_map(|m| {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(m, &mut i).as_bool() {
                return None;
            }
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let gap = i.rcMonitor.bottom - i.rcWork.bottom;
            let bar_h = if gap > 20 { gap } else { 48 * dx as i32 / 96 };
            Some(Screen { mon: i.rcMonitor, bar_h, key: (i.rcMonitor, i.rcWork, dx) })
        })
        .collect();
    // the order must not depend on how Windows lists them
    if out.len() > 2 {
        out[1..].sort_by_key(|s| (s.mon.left, s.mon.top));
    }
    out
}

unsafe fn class(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = GetClassNameW(h, &mut b) as usize;
    String::from_utf16_lossy(&b[..n])
}

/// An app that fills the whole display.
unsafe fn covers(h: HWND, m: &RECT) -> bool {
    let shell = ["Progman", "WorkerW", "BlurDeskWindow", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow"];
    let mut r = RECT::default();
    !h.is_invalid()
        && IsWindowVisible(h).as_bool()
        && !IsIconic(h).as_bool()
        && GetWindowRect(h, &mut r).is_ok()
        && r.left <= m.left
        && r.top <= m.top
        && r.right >= m.right
        && r.bottom >= m.bottom
        && !shell.contains(&class(h).as_str())
        && !sys::cloaked(h)
}

impl App {
    /// The display the panels are on.
    pub fn mon(&self) -> &Mon {
        &self.mons[self.at.get()]
    }

    pub fn screen(&self) -> &Screen {
        &self.mon().screen
    }

    pub fn is_bar(&self, h: HWND) -> bool {
        self.mons.iter().any(|m| m.bar == h)
    }

    /// The first bar is view BAR; the others come after all the panels.
    pub fn bar_view(i: usize) -> usize {
        if i == 0 {
            BAR
        } else {
            SETTINGS + i
        }
    }

    pub fn post_bars(&self, v: &Value) {
        for i in 0..self.mons.len() {
            self.post(App::bar_view(i), v);
        }
    }

    /// Highlights the button of the open panel, only on its own display.
    pub fn post_open(&self, kind: usize) {
        for i in 0..self.mons.len() {
            self.post(App::bar_view(i), &json!({"t": "panel", "open": if i == self.at.get() { kind } else { 0 }}));
        }
    }

    /// The display under the mouse, for shortcuts.
    pub unsafe fn mon_here(&self) -> usize {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let i = self.mons.iter().position(|m| PtInRect(&m.screen.mon, p).as_bool()).unwrap_or(0);
        if self.cfg.borrow().prefs.all_screens {
            i
        } else {
            0
        }
    }

    /// Moves the panels to another display.
    pub unsafe fn go(&self, i: usize) {
        if i == self.at.get() || i >= self.mons.len() {
            return;
        }
        self.close(false);
        if IsWindowVisible(self.panel).as_bool() {
            let _ = KillTimer(Some(self.panel), T_HIDE);
            let _ = ShowWindow(self.panel, SW_HIDE);
            let _ = DwmFlush();
            self.after_setup();
        }
        self.at.set(i);
        let (m, (w, h)) = (self.screen().mon, self.screen().size());
        let _ = SetWindowPos(self.panel, None, m.left, m.top, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        for (k, r) in self.panel_rects() {
            if let Some(v) = self.views.borrow_mut().get_mut(k) {
                if let Err(e) = v.rebase(&self.mon().panel_bg.brush, v2(w as f32, h as f32), self.screen().dpi()).and_then(|_| v.resize(r)) {
                    log(format!("display: {e}"));
                }
            }
        }
        self.restyle();
    }

    pub fn panel_rects(&self) -> [(usize, RECT); 4] {
        let s = self.screen();
        let (sw, ph) = s.size();
        let gap = (ph + s.bar_h) * 12 / 1000;
        let (size, left) = {
            let c = self.cfg.borrow();
            (c.prefs.drawer as i32, c.prefs.align == "left")
        };
        // search: 315:264, above its button
        let (fw, fh) = fit(sw * 34 / 100, 315, 264, ph - 2 * gap);
        let fl = (self.mon().buttons.get().1 - fw / 2).max(gap);
        // quick settings: bottom right corner
        let (qw, qh) = fit(400 * s.dpi() / 96, 100, 101, ph - 2 * gap);
        // settings and welcome setup: centre of the screen
        let (ew, eh) = fit((sw * 40 / 100).max(860 * s.dpi() / 96).min(sw - 2 * gap), 100, 69, ph - 2 * gap);
        let (el, et) = ((sw - ew) / 2, (ph - eh) / 2);
        [
            (DRAWER, self.drawer_rect(size, left)),
            (SEARCH, RECT { left: fl, top: ph - gap - fh, right: fl + fw, bottom: ph - gap }),
            (QUICK, RECT { left: sw - gap - qw, top: ph - gap - qh, right: sw - gap, bottom: ph - gap }),
            (SETTINGS, RECT { left: el, top: et, right: el + ew, bottom: et + eh }),
        ]
    }

    /// A full screen video keeps its display while another display is being used.
    unsafe fn full_screen(&self, m: &Mon) -> bool {
        let fg = GetForegroundWindow();
        let area = &m.screen.mon;
        let mut r = RECT::default();
        let here = !fg.is_invalid()
            && GetWindowRect(fg, &mut r).is_ok()
            && PtInRect(area, POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }).as_bool()
            && !["Progman", "WorkerW"].contains(&class(fg).as_str());
        let old = HWND(m.full.get() as _);
        let now = if covers(fg, area) {
            fg
        } else if !here && covers(old, area) {
            old
        } else {
            HWND::default()
        };
        m.full.set(now.0 as isize);
        !now.is_invalid()
    }

    /// Shows or hides every bar, refreshes its colours and keeps it above the Windows taskbar.
    pub unsafe fn update_bars(&self) {
        let all = self.cfg.borrow().prefs.all_screens;
        sys::hide_taskbars(all);
        let trays = sys::taskbars();
        let (panel, peek) = (IsWindowVisible(self.panel).as_bool(), IsWindowVisible(self.peekw).as_bool());
        for (i, m) in self.mons.iter().enumerate() {
            let hide = self.full_screen(m) || (i > 0 && !all);
            if hide != m.hidden.replace(hide) {
                let _ = ShowWindow(m.bar, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            if hide {
                continue;
            }
            let covered = (peek && self.peek.borrow().mon == i) || (panel && self.at.get() == i && !self.clear_of_bar());
            if !covered {
                let _ = m.bar_bg.refresh();
            }
            // our bar must get the clicks, not the invisible taskbar
            let mut h = m.bar;
            while let Ok(p) = GetWindow(h, GW_HWNDPREV) {
                if trays.contains(&p) {
                    let _ = SetWindowPos(m.bar, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    break;
                }
                h = p;
            }
        }
    }
}
