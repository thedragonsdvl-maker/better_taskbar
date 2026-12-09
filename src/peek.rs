//! Hovering (or long-pressing) a bar icon shows all its windows with live images (DWM thumbnails).
use crate::{screens::Screen, v2, App, PEEK, T_PEEK, T_WATCH};
use serde_json::json;
use std::time::Instant;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector3;

#[derive(Default)]
pub struct Peek {
    id: String,
    /// the display it is shown on
    pub mon: usize,
    /// centre of the icon on the bar
    x: i32,
    half: i32,
    pub on: bool,
    /// rise from the bar, or appear in place
    slide: bool,
    /// since when the mouse is no longer over it
    away: Option<Instant>,
    /// when the backdrop was captured
    warm: Option<Instant>,
    /// window corner, in panel coordinates
    pub origin: (i32, i32),
    wins: Vec<isize>,
    thumbs: Vec<(isize, RECT)>,
    anim: Option<(Instant, bool)>,
}

struct Card {
    hwnd: isize,
    w: i32,
    h: i32,
    x: i32,
    y: i32,
}

/// The real window size, even when it is minimized.
unsafe fn size_of_window(h: HWND, screen: (i32, i32)) -> (i32, i32) {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut r = RECT::default();
    if IsIconic(h).as_bool() && GetWindowPlacement(h, &mut p).is_ok() {
        if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
            return screen;
        }
        r = p.rcNormalPosition;
    } else {
        let _ = GetWindowRect(h, &mut r);
    }
    ((r.right - r.left).max(1), (r.bottom - r.top).max(1))
}

unsafe fn title(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = GetWindowTextW(h, &mut b) as usize;
    String::from_utf16_lossy(&b[..n])
}

impl App {
    fn peek_windows(&self, id: &str) -> Vec<isize> {
        self.tasks.borrow().iter().find(|t| t.id == id).map(|t| t.wins.clone()).unwrap_or_default()
    }

    /// The mouse just reached an icon: capture the backdrop during the hover delay, not after it.
    pub unsafe fn peek_warm(&self, mon: usize) {
        if IsWindowVisible(self.peekw).as_bool() {
            return;
        }
        self.peek_to(mon);
        if IsWindowVisible(self.panel).as_bool() && self.at.get() == mon {
            return;
        }
        if let Err(e) = self.mons[mon].panel_bg.refresh() {
            crate::log(format!("blur: {e}"));
        }
        self.peek.borrow_mut().warm = Some(Instant::now());
    }

    pub fn peek_screen(&self) -> &Screen {
        &self.mons[self.peek.borrow().mon].screen
    }

    unsafe fn peek_to(&self, mon: usize) {
        if self.peek.borrow().mon == mon {
            return;
        }
        self.peek_kill();
        {
            let mut p = self.peek.borrow_mut();
            p.mon = mon;
            p.warm = None;
        }
        let m = &self.mons[mon];
        let (w, h) = m.screen.size();
        if let Some(v) = self.views.borrow().get(PEEK) {
            if let Err(e) = v.rebase(&m.panel_bg.brush, v2(w as f32, h as f32), m.screen.dpi()) {
                crate::log(format!("display: {e}"));
            }
        }
        self.restyle();
    }

    pub unsafe fn peek_open(&self, id: &str, x: i32, w: i32, mon: usize) {
        let wins = self.peek_windows(id);
        let same = {
            let p = self.peek.borrow();
            p.on && p.id == id && p.mon == mon
        };
        if same || wins.is_empty() || (self.open.get() != 0 && !self.floating()) || self.views.borrow().len() <= PEEK {
            return;
        }
        self.peek_to(mon);
        // from one icon to another the panel is already visible: swap its content without rising again
        let visible = IsWindowVisible(self.peekw).as_bool();
        let warm = self.peek.borrow().warm.is_some_and(|t| t.elapsed().as_millis() < 400);
        if !warm {
            self.peek_warm(mon);
        }
        {
            let mut p = self.peek.borrow_mut();
            p.id = id.to_string();
            p.x = x;
            p.half = w / 2;
            p.wins = wins;
            p.on = true;
            p.away = None;
            p.slide = !visible;
        }
        self.peek_layout();
        self.peek_animate(true);
        SetTimer(Some(self.bar), T_WATCH, 50, None);
    }

    pub unsafe fn peek_close(&self) {
        let was = std::mem::take(&mut self.peek.borrow_mut().on);
        if !was {
            return;
        }
        let _ = KillTimer(Some(self.bar), T_WATCH);
        self.peek.borrow_mut().slide = true;
        self.peek_animate(false);
        let comp = self.views.borrow().get(PEEK).map(|v| v.comp.clone());
        if let Some(c) = comp {
            let _ = c.SendMouseInput(COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE, 0, POINT::default());
        }
    }

    /// Disappears at once, so it is not captured into the backdrop of the next panel.
    pub unsafe fn peek_kill(&self) {
        self.peek_close();
        if IsWindowVisible(self.peekw).as_bool() {
            let _ = KillTimer(Some(self.bar), T_PEEK);
            self.peek.borrow_mut().anim = None;
            self.peek_drop();
            let _ = ShowWindow(self.peekw, SW_HIDE);
            let _ = DwmFlush();
        }
    }

    /// Closes when the mouse has left both the icon and the panel.
    pub unsafe fn peek_watch(&self) {
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        let m = self.peek_screen().mon;
        let (x, y) = (c.x - m.left, c.y - m.top);
        let bar = m.bottom - m.top - self.peek_screen().bar_h;
        let r = self.views.borrow().get(PEEK).map(|v| v.rect).unwrap_or_default();
        let e = 8 * self.peek_screen().dpi() / 96;
        let gone = {
            let mut p = self.peek.borrow_mut();
            let over = if y >= bar {
                (x - p.x).abs() <= p.half && c.y < m.bottom
            } else {
                x >= r.left - e && x < r.right + e && y >= r.top - e
            };
            if over {
                p.away = None;
            }
            !over && p.away.get_or_insert_with(Instant::now).elapsed().as_millis() > 220
        };
        if gone {
            self.peek_close();
        }
    }

    /// Lays the windows out in rows centred above the icon and attaches the live thumbnails.
    unsafe fn peek_layout(&self) {
        let u = |v: i32| v * self.peek_screen().dpi() / 96;
        let sw = self.peek_screen().mon.right - self.peek_screen().mon.left;
        let ph = self.peek_screen().mon.bottom - self.peek_screen().mon.top - self.peek_screen().bar_h;
        let (pad, gap, head, edge) = (u(10), u(4), u(34), u(12));
        let (x, wins) = {
            let p = self.peek.borrow();
            (p.x, p.wins.clone())
        };
        let sizes: Vec<(i32, i32)> = wins.iter().map(|w| size_of_window(HWND(*w as _), (sw, ph))).collect();
        let mut th = u(165);
        let (cards, pw, phh) = loop {
            let (mut cards, mut cx, mut cy, mut wide) = (Vec::<Card>::new(), pad, pad, 0);
            for (w, (ww, wh)) in wins.iter().zip(&sizes) {
                let tw = (th as i64 * *ww as i64 / *wh as i64).clamp(u(130) as i64, th as i64 * 16 / 9) as i32;
                let cw = tw + 2 * u(8);
                if cx > pad && cx + cw + pad > sw * 85 / 100 {
                    cx = pad;
                    cy += head + th + u(8) + gap;
                }
                cards.push(Card { hwnd: *w, w: cw, h: head + th + u(8), x: cx, y: cy });
                cx += cw + gap;
                wide = wide.max(cx - gap + pad);
            }
            let tall = cy + head + th + u(8) + pad;
            if tall <= ph - 2 * edge || th < u(50) {
                break (cards, wide, tall);
            }
            th = th * 85 / 100;
        };
        let left = (x - pw / 2).min(sw - edge - pw).max(edge);
        let rect = RECT { left, top: ph - edge - phh, right: left + pw, bottom: ph - edge };
        if let Some(v) = self.views.borrow_mut().get_mut(PEEK) {
            if let Err(e) = v.resize(rect) {
                crate::log(format!("previews: {e}"));
            }
        }
        // the window only covers the panel and its shadow, leaving the rest of the screen usable
        let m = u(24);
        let (ox, oy) = ((rect.left - m).max(0), (rect.top - m).max(0));
        let (ow, oh) = ((rect.right + m).min(sw) - ox, ph - oy);
        let _ = self.peek_root.SetOffset(Vector3 {
            X: -ox as f32,
            Y: -oy as f32,
            Z: 0.0,
        });
        let mon = self.peek_screen().mon;
        let _ = SetWindowPos(self.peekw, Some(HWND_TOPMOST), mon.left + ox, mon.top + oy, ow, oh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        self.peek.borrow_mut().origin = (ox, oy);
        self.peek_drop();
        let mut thumbs = vec![];
        for (c, (ww, wh)) in cards.iter().zip(&sizes) {
            let Ok(t) = DwmRegisterThumbnail(self.peekw, HWND(c.hwnd as _)) else { continue };
            // fit into the card without distortion
            let (bw, bh) = (c.w - 2 * u(8), th);
            let k = (bw as f32 / *ww as f32).min(bh as f32 / *wh as f32);
            let (tw, tt) = ((*ww as f32 * k) as i32, (*wh as f32 * k) as i32);
            let l = rect.left - ox + c.x + u(8) + (bw - tw) / 2;
            let y = rect.top - oy + c.y + head + (bh - tt) / 2;
            thumbs.push((t, RECT { left: l, top: y, right: l + tw, bottom: y + tt }));
        }
        self.peek.borrow_mut().thumbs = thumbs;
        let fg = GetForegroundWindow();
        let items: Vec<_> = cards
            .iter()
            .map(|c| json!({"h": c.hwnd.to_string(), "title": title(HWND(c.hwnd as _)), "x": c.x, "y": c.y, "w": c.w, "ht": c.h, "active": c.hwnd == fg.0 as isize, "min": IsIconic(HWND(c.hwnd as _)).as_bool(), "mon": if self.mons.len() > 1 { self.mon_of(HWND(c.hwnd as _)) + 1 } else { 0 }}))
            .collect();
        let (icon, full) = self.task_icon(&self.peek.borrow().id);
        self.post(PEEK, &json!({"t": "windows", "items": items, "head": head, "icon": icon, "full": full}));
    }

    unsafe fn peek_drop(&self) {
        for (t, _) in self.peek.borrow_mut().thumbs.drain(..) {
            let _ = DwmUnregisterThumbnail(t);
        }
    }

    /// Windows draws the thumbnails separately from the panel, so they are moved in step with it.
    unsafe fn peek_animate(&self, open: bool) {
        self.peek.borrow_mut().anim = Some((Instant::now(), open));
        if let Err(e) = self.peek_glass(open) {
            crate::log(format!("previews: {e}"));
        }
        SetTimer(Some(self.bar), T_PEEK, 10, None);
        self.peek_frame();
    }

    fn peek_rise(&self) -> f32 {
        if self.peek.borrow().slide {
            (self.peek_screen().mon.bottom - self.peek_screen().mon.top) as f32 * 0.038
        } else {
            0.0
        }
    }

    fn peek_glass(&self, open: bool) -> Result<()> {
        let rise = self.peek_rise();
        let views = self.views.borrow();
        let v = &views[PEEK];
        let home = Vector3 { X: v.rect.left as f32, Y: v.rect.top as f32, Z: 0.0 };
        let e = self.bezier(0.22, 0.25, 0.0, 1.0)?;
        if open {
            v.root.StopAnimation(&HSTRING::from("Opacity"))?;
            v.root.SetOpacity(if rise > 0.0 { 0.0 } else { 0.4 })?;
            v.root.SetOffset(Vector3 { Y: home.Y + rise, ..home })?;
            self.vec3(&v.root, "Offset", home, 300, &e)?;
            self.scalar(&v.root, "Opacity", 1.0, 0, 115)
        } else {
            self.vec3(&v.root, "Offset", Vector3 { Y: home.Y + rise * 0.4, ..home }, 130, &e)?;
            self.scalar(&v.root, "Opacity", 0.0, 0, 115)
        }
    }

    pub unsafe fn peek_frame(&self) {
        let Some((t0, open)) = self.peek.borrow().anim else { return };
        let t = t0.elapsed().as_secs_f32() * 1000.0 * 1000.0 / self.pace(1000) as f32;
        let rise = self.peek_rise();
        let (alpha, dy, done) = if open {
            let k = (t / 300.0).min(1.0);
            ((t - 20.0) / 115.0, rise * (1.0 - k).powi(4), k >= 1.0)
        } else {
            let k = (t / 130.0).min(1.0);
            (1.0 - t / 95.0, rise * 0.4 * (1.0 - (1.0 - k).powi(4)), k >= 1.0)
        };
        for (h, r) in &self.peek.borrow().thumbs {
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
                rcDestination: RECT { top: r.top + dy as i32, bottom: r.bottom + dy as i32, ..*r },
                opacity: (alpha.clamp(0.0, 1.0) * 255.0) as u8,
                fVisible: true.into(),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(*h, &p);
        }
        if done {
            let _ = KillTimer(Some(self.bar), T_PEEK);
            self.peek.borrow_mut().anim = None;
            if !open {
                self.peek_drop();
                let _ = ShowWindow(self.peekw, SW_HIDE);
            }
        }
    }

    /// A window was closed or opened while the panel is on screen.
    pub unsafe fn peek_refresh(&self) {
        let now = self.peek_windows(&self.peek.borrow().id);
        if !self.peek.borrow().on || now == self.peek.borrow().wins {
            return;
        }
        if now.is_empty() {
            return self.peek_close();
        }
        self.peek.borrow_mut().wins = now;
        self.peek_layout();
        self.peek.borrow_mut().anim = Some((Instant::now() - std::time::Duration::from_secs(2), true));
        self.peek_frame();
    }

    pub unsafe fn peek_pick(&self, hwnd: &str, close: bool) {
        let h: isize = hwnd.parse().unwrap_or(0);
        if !self.peek.borrow().wins.contains(&h) {
            return;
        }
        if close {
            let _ = PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        } else {
            self.peek_close();
            self.fly_open(h);
        }
    }
}
