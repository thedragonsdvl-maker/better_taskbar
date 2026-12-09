//! Windows fly out of their icon when opened and back into it when minimized.
//! A minimized window is a picture cut into thin strips, bent like a genie going into its lamp; the
//! picture is kept for the way back. Other windows are live DWM thumbnails that grow out of the icon,
//! and an app that is still starting gets a card with its icon.
use crate::{blur, data_dir, log, rgba, sys, v2, App, MSG_FRAME};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Instant;
use windows::core::{Result, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::*;
use windows_numerics::{Matrix4x4, Vector3};

/// Centre and size, in screen coordinates.
#[derive(Clone, Copy)]
struct Place {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Place {
    fn of(r: RECT) -> Place {
        let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        Place { x: r.left as f32 + w / 2.0, y: r.top as f32 + h / 2.0, w, h }
    }

    /// `k` moves the centre sideways, `e` does the rest, so the path is slightly curved.
    fn to(self, b: Place, k: f32, e: f32) -> Place {
        let mix = |p: f32, q: f32, t: f32| p + (q - p) * t;
        Place { x: mix(self.x, b.x, k), y: mix(self.y, b.y, e), w: mix(self.w, b.w, e), h: mix(self.h, b.h, e) }
    }
}

struct Card {
    root: ContainerVisual,
    back: SpriteVisual,
    icon: SpriteVisual,
    clip: RectangleClip,
    unit: f32,
}

/// The picture of a window, as strips that the compositor moves all in the same frame.
pub struct Cloth {
    root: ContainerVisual,
    strips: Vec<SpriteVisual>,
    w: f32,
    h: f32,
}

/// Height of a strip, in pixels.
const STRIP: i32 = 6;
/// How many pictures of minimized windows are kept.
const KEEP: usize = 5;

enum Step {
    /// from the icon to the window's place
    Out,
    /// the real window was activated and is being drawn underneath
    Hold,
    /// the copy is in place; the real window is about to be minimized
    Ready,
    In,
    /// the card fades into the new window, or away
    Land(Place),
}

pub struct Fly {
    step: Step,
    t0: Instant,
    from: Place,
    to: Place,
    now: Place,
    win: isize,
    thumb: isize,
    cloth: Option<Cloth>,
    /// 0 = the window in its place, 1 = inside the icon
    k: f32,
    card: Option<Card>,
    /// a starting app: its id, the windows it already had, the foreground window, and the last check
    start: Option<(String, Vec<isize>, isize, Instant)>,
}

static PULSE: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);

/// Posts one message per displayed frame, for as long as something is flying.
fn pulse(bar: HWND) {
    let h = bar.0 as isize;
    if PULSE.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(move || unsafe {
        while PULSE.load(SeqCst) {
            if DwmFlush().is_err() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if !PENDING.swap(true, SeqCst) {
                let _ = PostMessageW(Some(HWND(h as _)), MSG_FRAME, WPARAM(0), LPARAM(0));
            }
        }
    });
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The shape of a window on its way into an icon: for every strip edge its y, left and right.
fn genie(win: Place, icon: Place, k: f32, n: usize, strip: f32) -> Vec<[f32; 3]> {
    let (top, bottom) = (win.y - win.h / 2.0, win.y + win.h / 2.0);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    // the last strip may be shorter
    let edge = |v: usize| (v as f32 * strip).min(1.0);
    // the funnel needs room below the window and must not get too flat (an icon on another display);
    // otherwise the window simply shrinks
    let room = icon.y - top;
    if room < win.h * 0.35 || (icon.x - win.x).abs() > room * 2.0 {
        let p = win.to(Place { h: icon.w * win.h / win.w.max(1.0), ..icon }, smooth(k), smooth(k));
        return (0..=n).map(|v| [p.y - p.h / 2.0 + p.h * edge(v), p.x - p.w / 2.0, p.x + p.w / 2.0]).collect();
    }
    // first the bottom is pulled into the icon, then the rest slides after it
    let bend = smooth(k / 0.5);
    let y0 = mix(top, icon.y, smooth((k - 0.22) / 0.78));
    let y1 = mix(bottom, icon.y, smooth(k / 0.5));
    (0..=n)
        .map(|v| {
            let y = mix(y0, y1, edge(v));
            let s = smooth((y - top) / room) * bend;
            [y, mix(win.x - win.w / 2.0, icon.x - icon.w / 2.0, s), mix(win.x + win.w / 2.0, icon.x + icon.w / 2.0, s)]
        })
        .collect()
}

/// The visible edges of a window that is not minimized.
pub unsafe fn bounds(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
        return None;
    }
    DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
    (r.right - r.left > 60 && r.bottom - r.top > 40).then_some(r)
}

/// Turns the Windows minimize and restore animation of one window off, while ours runs.
unsafe fn quiet(h: isize, on: bool) {
    let v = BOOL(on as i32);
    let _ = DwmSetWindowAttribute(HWND(h as _), DWMWA_TRANSITIONS_FORCEDISABLED, &v as *const _ as _, 4);
}

impl App {
    fn can_fly(&self) -> bool {
        let c = self.cfg.borrow();
        c.prefs.anim && c.prefs.fly
    }

    /// The icon that was just clicked, or the apps button after a key press.
    fn fly_from(&self) -> Place {
        let square = |x: i32, y: i32, s: i32| Place { x: x as f32, y: y as f32, w: s as f32, h: s as f32 };
        if let Some((t, p)) = self.tap.get().filter(|t| t.0.elapsed().as_millis() < 700) {
            let _ = t;
            let m = self.mons.iter().find(|m| unsafe { PtInRect(&m.screen.mon, p).as_bool() }).unwrap_or(self.mon());
            let top = m.screen.mon.bottom - m.screen.bar_h;
            let y = if p.y >= top { top + m.screen.bar_h / 2 } else { p.y };
            return square(p.x, y, m.screen.bar_h * 6 / 10);
        }
        let s = self.screen();
        square(s.mon.left + self.mon().buttons.get().0, s.mon.bottom - s.bar_h / 2, s.bar_h * 6 / 10)
    }

    /// Where a window is, or where it will be once restored.
    unsafe fn home_of(&self, h: HWND) -> Option<RECT> {
        if let Some(r) = bounds(h).or_else(|| self.seen.borrow().get(&(h.0 as isize)).copied()) {
            return Some(r);
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut p).ok()?;
        if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
            return Some(self.mons[self.mon_of(h)].screen.key.1);
        }
        Some(p.rcNormalPosition)
    }

    pub unsafe fn mon_of(&self, h: HWND) -> usize {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY), &mut i);
        self.mons.iter().position(|m| m.screen.mon == i.rcMonitor).unwrap_or(0)
    }

    /// Takes a picture of a window that is in front.
    unsafe fn fly_cloth(&self, r: RECT) -> Option<Cloth> {
        let inside = self.mons.iter().any(|m| {
            let a = m.screen.mon;
            r.left >= a.left - 8 && r.top >= a.top - 8 && r.right <= a.right + 8 && r.bottom <= a.bottom + 8
        });
        if !inside || IsWindowVisible(self.panel).as_bool() {
            return None;
        }
        let px = blur::shot(r)?;
        let make = || -> Result<Cloth> {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let pic = self.gpu.surface(&px, w as u32, h as u32)?;
            let root = self.c.CreateContainerVisual()?;
            // neighbouring strips share an edge, which must not be blended with what is behind
            root.SetBorderMode(CompositionBorderMode::Hard)?;
            let mut strips = vec![];
            for y in (0..h).step_by(STRIP as usize) {
                let b = self.c.CreateSurfaceBrushWithSurface(&pic)?;
                b.SetStretch(CompositionStretch::None)?;
                b.SetHorizontalAlignmentRatio(0.0)?;
                b.SetVerticalAlignmentRatio(0.0)?;
                b.SetOffset(v2(0.0, -y as f32))?;
                let s = self.c.CreateSpriteVisual()?;
                s.SetSize(v2(w as f32, STRIP.min(h - y) as f32))?;
                s.SetBrush(&b)?;
                root.Children()?.InsertAtTop(&s)?;
                strips.push(s);
            }
            Ok(Cloth { root, strips, w: w as f32, h: h as f32 })
        };
        make().map_err(|e| log(format!("minimize animation: {e}"))).ok()
    }

    /// Brings a window to the front; a minimized one comes out of its icon.
    pub unsafe fn fly_open(&self, win: isize) {
        self.fly_stop();
        let h = HWND(win as _);
        let home = self.home_of(h).filter(|_| self.can_fly() && IsIconic(h).as_bool());
        let Some(home) = home else { return sys::activate(h) };
        let cloth = {
            let mut all = self.shots.borrow_mut();
            all.iter().position(|s| s.0 == win).map(|i| all.remove(i).1)
        };
        let thumb = if cloth.is_some() { 0 } else { DwmRegisterThumbnail(self.fx, h).unwrap_or(0) };
        if cloth.is_none() && thumb == 0 {
            return sys::activate(h);
        }
        quiet(win, true);
        let (from, to) = (self.fly_from(), Place::of(home));
        self.fly_start(Fly { step: Step::Out, t0: Instant::now(), from, to, now: from, win, thumb, cloth, k: 1.0, card: None, start: None });
    }

    pub unsafe fn fly_minimize(&self, win: isize) {
        self.fly_stop();
        let h = HWND(win as _);
        let home = bounds(h).filter(|_| self.can_fly());
        let Some(home) = home else {
            let _ = ShowWindowAsync(h, SW_MINIMIZE);
            return;
        };
        // the previews would be in the picture
        self.peek_kill();
        let cloth = self.fly_cloth(home);
        let thumb = if cloth.is_some() { 0 } else { DwmRegisterThumbnail(self.fx, h).unwrap_or(0) };
        self.seen.borrow_mut().insert(win, home);
        quiet(win, true);
        let (from, to) = (self.fly_from(), Place::of(home));
        self.fly_start(Fly { step: Step::Ready, t0: Instant::now(), from, to, now: to, win, thumb, cloth, k: 0.0, card: None, start: None });
    }

    /// The app is starting: a card with its icon grows to where its window will probably appear.
    pub unsafe fn fly_launch(&self, id: &str) {
        self.fly_stop();
        if !self.can_fly() {
            return;
        }
        // nothing to wait for when the app is already on screen
        let had = self.tasks.borrow().iter().find(|t| t.id == id).map(|t| t.wins.clone()).unwrap_or_default();
        if had.iter().any(|w| bounds(HWND(*w as _)).is_some()) {
            return;
        }
        let Some((icon, full)) = self.apps.borrow().iter().find(|a| a.id == id).map(|a| (a.icon.clone(), a.full)) else { return };
        let from = self.fly_from();
        let at = POINT { x: from.x as i32, y: from.y as i32 };
        let s = &self.mons.iter().find(|m| PtInRect(&m.screen.mon, at).as_bool()).unwrap_or(self.mon()).screen;
        let (w, h) = s.size();
        let (cw, ch) = (w / 2, h * 62 / 100);
        let (l, t) = (s.mon.left + (w - cw) / 2, s.mon.top + (h - ch) / 2);
        let home = self.homes.borrow().get(id).copied().unwrap_or(RECT { left: l, top: t, right: l + cw, bottom: t + ch });
        let card = match self.fly_card(&icon, full, s.dpi() as f32 / 96.0) {
            Ok(c) => c,
            Err(e) => return log(format!("launch animation: {e}")),
        };
        let now = Instant::now();
        self.fly_start(Fly {
            step: Step::Out,
            t0: now,
            from,
            to: Place::of(home),
            now: from,
            win: 0,
            thumb: 0,
            cloth: None,
            k: 0.0,
            card: Some(card),
            start: Some((id.to_string(), had, GetForegroundWindow().0 as isize, now)),
        });
    }

    unsafe fn fly_card(&self, icon: &str, full: bool, unit: f32) -> Result<Card> {
        let c = &self.c;
        let root = c.CreateContainerVisual()?;
        let back = c.CreateSpriteVisual()?;
        let t = self.cfg.borrow().prefs.tint_rgb();
        back.SetBrush(&c.CreateColorBrushWithColor(rgba(246, t.0, t.1, t.2))?)?;
        let z = v2(0.0, 0.0);
        let clip = c.CreateRectangleClipWithSidesAndRadius(0.0, 0.0, 1.0, 1.0, z, z, z, z)?;
        root.SetClip(&clip)?;
        let pic = c.CreateSpriteVisual()?;
        if !icon.is_empty() {
            pic.SetBrush(&self.gpu.image(c, &data_dir().join("ui").join("icons").join(icon))?)?;
        }
        if full {
            // icons that fill their square get the same rounded shape as on the bar
            let k = self.cfg.borrow().prefs.shape as f32 / 100.0;
            let r = v2(64.0 * k, 64.0 * k);
            pic.SetClip(&c.CreateRectangleClipWithSidesAndRadius(0.0, 0.0, 64.0, 64.0, r, r, r, r)?)?;
        }
        pic.SetSize(v2(64.0, 64.0))?;
        root.Children()?.InsertAtTop(&back)?;
        root.Children()?.InsertAtTop(&pic)?;
        self.fx_root.Children()?.InsertAtTop(&root)?;
        Ok(Card { root, back, icon: pic, clip, unit })
    }

    unsafe fn fly_start(&self, f: Fly) {
        if let Some(c) = &f.cloth {
            let _ = self.fx_root.Children().and_then(|k| k.InsertAtTop(&c.root));
        }
        let first = if matches!(f.step, Step::Ready) { 1.0 } else { 0.0 };
        self.fly_draw(&f, first);
        *self.fly.borrow_mut() = Some(f);
        let _ = SetWindowPos(self.fx, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        pulse(self.bar);
    }

    unsafe fn fly_draw(&self, f: &Fly, alpha: f32) {
        let (p, a) = (f.now, alpha.clamp(0.0, 1.0));
        let (l, t) = (p.x - p.w / 2.0 - self.fx_at.0 as f32, p.y - p.h / 2.0 - self.fx_at.1 as f32);
        if f.thumb != 0 {
            let h = p.w * f.to.h / f.to.w.max(1.0);
            let t = p.y - h / 2.0 - self.fx_at.1 as f32;
            let d = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
                rcDestination: RECT { left: l.round() as i32, top: t.round() as i32, right: (l + p.w).round() as i32, bottom: (t + h).round() as i32 },
                opacity: (a * 255.0) as u8,
                fVisible: true.into(),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(f.thumb, &d);
        }
        if let Some(c) = &f.cloth {
            let _ = c.draw(&genie(f.to, f.from, f.k, c.strips.len(), STRIP as f32 / c.h), self.fx_at, a);
        }
        if let Some(c) = &f.card {
            let _ = c.draw(l, t, p.w, p.h, a);
        }
    }

    unsafe fn fly_end(&self, f: Fly) {
        PULSE.store(false, SeqCst);
        if f.thumb != 0 {
            let _ = DwmUnregisterThumbnail(f.thumb);
        }
        if f.win != 0 {
            quiet(f.win, false);
        }
        if let Some(c) = f.cloth {
            let _ = self.fx_root.Children().and_then(|k| k.Remove(&c.root));
            if matches!(f.step, Step::Ready | Step::In) {
                let mut all = self.shots.borrow_mut();
                all.retain(|s| s.0 != f.win && IsWindow(Some(HWND(s.0 as _))).as_bool());
                all.push((f.win, c));
                if all.len() > KEEP {
                    all.remove(0);
                }
            }
        }
        if let Some(c) = &f.card {
            let _ = self.fx_root.Children().and_then(|k| k.Remove(&c.root));
        }
        let _ = ShowWindow(self.fx, SW_HIDE);
    }

    /// Finishes at once. Returns the window that was being opened.
    pub unsafe fn fly_stop(&self) -> Option<isize> {
        let f = self.fly.borrow_mut().take()?;
        let (win, opening) = (f.win, f.start.is_none() && matches!(f.step, Step::Out | Step::Hold));
        match f.step {
            Step::Out if opening => sys::activate(HWND(win as _)),
            Step::Ready => {
                let _ = ShowWindowAsync(HWND(win as _), SW_MINIMIZE);
            }
            _ => {}
        }
        self.fly_end(f);
        opening.then_some(win)
    }

    pub unsafe fn fly_frame(&self) {
        PENDING.store(false, SeqCst);
        let Some(mut f) = self.fly.borrow_mut().take() else { return };
        let ms = f.t0.elapsed().as_secs_f32() * 1000.0;
        let t = ms * 1000.0 / self.pace(1000).max(1) as f32;
        let h = HWND(f.win as _);
        let mut alpha = 1.0;
        let mut done = false;
        match f.step {
            Step::Out => {
                let k = (t / if f.cloth.is_some() { 300.0 } else { 400.0 }).min(1.0);
                f.k = (1.0 - k).powf(1.4);
                f.now = f.from.to(f.to, 1.0 - (1.0 - k).powf(2.5), 1.0 - (1.0 - k).powi(3));
                alpha = t / 60.0;
                if let Some((id, had, fg0, last)) = &mut f.start {
                    if last.elapsed().as_millis() > 45 {
                        *last = Instant::now();
                        self.refresh_tasks();
                        let fg = GetForegroundWindow().0 as isize;
                        let wins = self.tasks.borrow().iter().find(|t| t.id == *id).map(|t| t.wins.clone()).unwrap_or_default();
                        let new = wins.into_iter().filter(|w| !had.contains(w) || (*w == fg && fg != *fg0)).find_map(|w| bounds(HWND(w as _)));
                        if new.is_some() || ms > 1800.0 {
                            f.to = new.map(Place::of).unwrap_or(f.now);
                            f.step = Step::Land(f.now);
                            f.t0 = Instant::now();
                        }
                    }
                } else if k >= 1.0 {
                    sys::activate(h);
                    f.step = Step::Hold;
                    f.t0 = Instant::now();
                }
            }
            Step::Hold => {
                // apps need a moment to draw themselves after being restored
                let ready = !IsIconic(h).as_bool() || ms > 400.0;
                alpha = if ready { 1.0 - (ms - 90.0) / 90.0 } else { 1.0 };
                done = alpha <= 0.0;
            }
            Step::Ready => {
                if ms > 20.0 {
                    let _ = ShowWindowAsync(h, SW_MINIMIZE);
                    f.step = Step::In;
                    f.t0 = Instant::now();
                }
            }
            Step::In => {
                let k = (t / 270.0).min(1.0);
                f.k = k;
                f.now = f.to.to(f.from, smooth(k), smooth(k));
                alpha = (1.0 - k) / 0.12;
                done = k >= 1.0;
            }
            Step::Land(from) => {
                let k = (t / 200.0).min(1.0);
                let e = 1.0 - (1.0 - k).powi(3);
                f.now = from.to(f.to, e, e);
                alpha = (1.0 - k) / 0.75;
                done = k >= 1.0;
            }
        }
        if done || (f.win != 0 && !IsWindow(Some(h)).as_bool()) {
            return self.fly_end(f);
        }
        self.fly_draw(&f, alpha);
        *self.fly.borrow_mut() = Some(f);
    }
}

impl Cloth {
    fn draw(&self, edges: &[[f32; 3]], at: (i32, i32), alpha: f32) -> Result<()> {
        self.root.SetOpacity(alpha)?;
        for (s, e) in self.strips.iter().zip(edges.windows(2)) {
            let ([y0, l0, r0], [y1, l1, r1]) = (e[0], e[1]);
            let h = s.Size()?.Y;
            // narrowed and slanted, so the outline is a smooth curve instead of steps
            let sx = (r0 - l0 + r1 - l1) / 2.0 / self.w;
            s.SetTransformMatrix(Matrix4x4 {
                M11: sx,
                M21: (l1 + r1 - l0 - r0) / 2.0 / h,
                M22: (y1 - y0) / h,
                M33: 1.0,
                M41: (l0 + r0) / 2.0 - self.w * sx / 2.0 - at.0 as f32,
                M42: y0 - at.1 as f32,
                M44: 1.0,
                ..Default::default()
            })?;
        }
        Ok(())
    }
}

impl Card {
    fn draw(&self, l: f32, t: f32, w: f32, h: f32, alpha: f32) -> Result<()> {
        self.root.SetOffset(Vector3 { X: l, Y: t, Z: 0.0 })?;
        self.root.SetSize(v2(w, h))?;
        self.root.SetOpacity(alpha)?;
        self.back.SetSize(v2(w, h))?;
        self.clip.SetRight(w)?;
        self.clip.SetBottom(h)?;
        let r = (w.min(h) * 0.3).min(12.0 * self.unit);
        let r = v2(r, r);
        self.clip.SetTopLeftRadius(r)?;
        self.clip.SetTopRightRadius(r)?;
        self.clip.SetBottomLeftRadius(r)?;
        self.clip.SetBottomRightRadius(r)?;
        // the icon starts as large as on the bar
        let s = (w.min(h)).min(88.0 * self.unit);
        self.icon.SetScale(Vector3 { X: s / 64.0, Y: s / 64.0, Z: 1.0 })?;
        self.icon.SetOffset(Vector3 { X: (w - s) / 2.0, Y: (h - s) / 2.0, Z: 0.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genie_shape() {
        let win = Place { x: 800.0, y: 500.0, w: 1000.0, h: 600.0 };
        let icon = Place { x: 1300.0, y: 1416.0, w: 28.0, h: 28.0 };
        let ends = |k| {
            let g = genie(win, icon, k, 10, 0.1);
            (g[0], g[10])
        };
        assert_eq!(ends(0.0), ([200.0, 300.0, 1300.0], [800.0, 300.0, 1300.0]));
        let (a, b) = ends(1.0);
        assert!((a[0] - 1416.0).abs() < 0.1 && (b[2] - b[1] - 28.0).abs() < 0.1);
        // half way the bottom is already narrow, the top still wide
        let (a, b) = ends(0.5);
        assert!(a[2] - a[1] > 700.0 && b[2] - b[1] < 60.0);
        for k in 0..=20 {
            assert!(genie(win, icon, k as f32 / 20.0, 40, 0.025).windows(2).all(|e| e[1][0] >= e[0][0] - 0.01));
        }
    }
}
