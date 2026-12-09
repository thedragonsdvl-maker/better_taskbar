//! Opening and closing panels, animations, menus and mouse input.
use crate::{cats, log, radio, sys, v2, App, BAR, DESK, DRAWER, PEEK, QUICK, SEARCH, SETTINGS, T_HIDE};
use serde_json::{json, Value};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{Interface, Result, HSTRING};
use windows::Foundation::TimeSpan;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateRectRgn, PtInRect, ScreenToClient, SetWindowRgn};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::*;
use windows_numerics::Vector3;

fn ms(v: i64) -> TimeSpan {
    TimeSpan { Duration: v * 10_000 }
}

impl App {
    pub fn bezier(&self, a: f32, b: f32, c: f32, d: f32) -> Result<CompositionEasingFunction> {
        self.c.CreateCubicBezierEasingFunction(v2(a, b), v2(c, d))?.cast()
    }

    pub fn scalar(&self, v: &ContainerVisual, prop: &str, to: f32, delay: i64, dur: i64) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &self.c.CreateLinearEasingFunction()?)?;
        a.SetDuration(ms(self.pace(dur)))?;
        a.SetDelayTime(ms(if delay > 0 { self.pace(delay) } else { 0 }))?;
        v.StartAnimation(&HSTRING::from(prop), &a)
    }

    pub fn vec3(&self, v: &ContainerVisual, prop: &str, to: Vector3, dur: i64, e: &CompositionEasingFunction) -> Result<()> {
        let a = self.c.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, e)?;
        a.SetDuration(ms(self.pace(dur)))?;
        v.StartAnimation(&HSTRING::from(prop), &a)
    }

    /// Curves and durations were measured frame by frame from a screen recording.
    /// Without a start key frame an animation begins at the current state, so it can be interrupted at any time.
    fn animate(&self, kind: usize, open: bool, fresh: bool) -> Result<()> {
        let views = self.views.borrow();
        let v = &views[kind];
        let screen_h = self.screen().mon.bottom - self.screen().mon.top;
        if kind == DRAWER {
            let one = Vector3 { X: 1.0, Y: 1.0, Z: 1.0 };
            let small = Vector3 { X: 0.3, Y: 0.3, Z: 1.0 };
            // the pivot is the button on the bar
            let px = self.mon().buttons.get().0 - v.rect.left;
            let py = screen_h - self.screen().bar_h / 2 - v.rect.top;
            v.root.SetCenterPoint(Vector3 {
                X: px as f32,
                Y: py as f32,
                Z: 0.0,
            })?;
            if open {
                v.root.StopAnimation(&HSTRING::from("Opacity"))?;
                v.root.SetOpacity(1.0)?;
                if fresh {
                    v.root.StopAnimation(&HSTRING::from("Scale"))?;
                    v.root.SetScale(small)?;
                    v.content.StopAnimation(&HSTRING::from("Opacity"))?;
                    v.content.SetOpacity(0.0)?;
                }
                self.vec3(&v.root, "Scale", one, 374, &self.bezier(0.236, 0.408, 0.087, 0.917)?)?;
                self.scalar(&v.content, "Opacity", 1.0, if fresh { 45 } else { 0 }, 150)?;
            } else {
                self.vec3(&v.root, "Scale", small, 226, &self.bezier(0.424, 0.0, 0.534, 1.0)?)?;
                self.scalar(&v.content, "Opacity", 0.0, 40, 130)?;
                self.scalar(&v.root, "Opacity", 0.0, 180, 45)?;
            }
        } else {
            let home = Vector3 {
                X: v.rect.left as f32,
                Y: v.rect.top as f32,
                Z: 0.0,
            };
            let drop = screen_h as f32 * 0.038;
            let e = self.bezier(0.22, 0.25, 0.0, 1.0)?;
            if open {
                if fresh {
                    v.root.StopAnimation(&HSTRING::from("Offset"))?;
                    v.root.SetOffset(Vector3 { Y: home.Y + drop, ..home })?;
                }
                self.vec3(&v.root, "Offset", home, 300, &e)?;
                self.scalar(&v.root, "Opacity", 1.0, 0, 115)?;
            } else {
                self.vec3(
                    &v.root,
                    "Offset",
                    Vector3 {
                        Y: home.Y + drop * 0.4,
                        ..home
                    },
                    130,
                    &e,
                )?;
                self.scalar(&v.root, "Opacity", 0.0, 0, 115)?;
            }
        }
        Ok(())
    }

    pub unsafe fn show(&self, kind: usize) {
        let was = self.open.get();
        if was == kind || self.views.borrow().len() <= kind {
            return;
        }
        self.peek_kill();
        let visible = IsWindowVisible(self.panel).as_bool();
        if was != 0 {
            let _ = self.animate(was, false, false);
            self.post(was, &json!({"t": "closed"}));
        } else {
            self.prev_fg.set(GetForegroundWindow().0 as isize);
        }
        self.open.set(kind);
        if kind == QUICK {
            self.last_status.borrow_mut().clear();
            radio::update(self.bar, None);
        }
        // the backdrop is captured while the panel is not on screen yet
        if !visible {
            if let Err(e) = self.mon().panel_bg.refresh() {
                log(format!("blur: {e}"));
            }
        }
        let _ = KillTimer(Some(self.panel), T_HIDE);
        // bring the new panel to the front
        if let Some(v) = self.views.borrow().get(kind) {
            let _ = v.root.Parent().and_then(|p| p.Children()).and_then(|c| {
                c.Remove(&v.root)?;
                c.InsertAtTop(&v.root)
            });
        }
        self.post(kind, &json!({"t": "opened"}));
        if let Err(e) = self.animate(kind, true, !visible || was != 0) {
            log(format!("animation: {e}"));
        }
        self.shape_panel();
        let _ = ShowWindow(self.panel, SW_SHOW);
        let _ = SetForegroundWindow(self.panel);
        self.focus();
        self.post_open(kind);
    }

    pub unsafe fn focus(&self) {
        let k = self.open.get();
        let ctl = self.views.borrow().get(k).map(|v| v.ctl.clone());
        if let (Some(c), true) = (ctl, k != 0) {
            let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }

    pub unsafe fn close(&self, restore: bool) {
        let k = self.open.replace(0);
        if k == 0 {
            return;
        }
        // otherwise the last hovered element stays highlighted when reopened
        let comp = self.views.borrow().get(k).map(|v| v.comp.clone());
        if let Some(c) = comp {
            let _ = c.SendMouseInput(COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE, 0, POINT::default());
        }
        let _ = self.animate(k, false, false);
        self.post(k, &json!({"t": "closed"}));
        self.post_open(0);
        SetTimer(Some(self.panel), T_HIDE, self.pace(250) as u32, None);
        let prev = HWND(self.prev_fg.get() as _);
        if restore && IsWindow(Some(prev)).as_bool() && !IsIconic(prev).as_bool() {
            let _ = SetForegroundWindow(prev);
        }
    }

    /// Settings and the welcome setup behave like a normal window: they stay open while other
    /// things are clicked, so they must not block the rest of the screen.
    pub fn floating(&self) -> bool {
        self.open.get() == SETTINGS
    }

    /// The bar was used: panels make room, except for the settings window.
    unsafe fn leave_panel(&self) {
        if !self.floating() {
            self.close(true);
        }
    }

    /// Moves the settings window with the mouse; the compositor keeps the blur fixed on screen.
    unsafe fn drag_to(&self, p: POINT, done: bool) {
        let Some((from, r)) = self.drag.get() else { return };
        let m = self.screen().mon;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let left = (r.left + p.x - from.x).clamp(0, (m.right - m.left - w).max(0));
        let top = (r.top + p.y - from.y).clamp(0, (m.bottom - m.top - self.screen().bar_h - h).max(0));
        if let Some(v) = self.views.borrow_mut().get_mut(SETTINGS) {
            v.rect = RECT { left, top, right: left + w, bottom: top + h };
            let _ = v.root.StopAnimation(&HSTRING::from("Offset"));
            let _ = v.root.SetOffset(Vector3 { X: left as f32, Y: top as f32, Z: 0.0 });
        }
        if done {
            self.drag.set(None);
            self.shape_panel();
        }
    }

    unsafe fn shape_panel(&self) {
        let r = self.views.borrow().get(SETTINGS).map(|v| v.rect).unwrap_or_default();
        let m = 40 * self.screen().dpi() / 96;
        let rgn = self.floating().then(|| CreateRectRgn(r.left - m, r.top - m, r.right + m, r.bottom + m * 2));
        SetWindowRgn(self.panel, rgn, true);
    }

    pub unsafe fn setup_page(&self, on: bool) {
        self.setup.set(on);
        let web = self.views.borrow().get(SETTINGS).map(|v| v.web.clone());
        if let Some(w) = web {
            let page = if on { "setup" } else { "settings" };
            let _ = w.Navigate(&HSTRING::from(format!("https://blurdesk.example/{page}.html")));
        }
        self.shape_panel();
    }

    /// After the last step the same view becomes the settings page.
    pub unsafe fn after_setup(&self) {
        if self.setup.get() && self.cfg.borrow().setup_done {
            self.setup_page(false);
        }
    }

    /// The complete, ordered app list of the bar or the desktop.
    fn set_list(&self, v: &Value, desk: bool) {
        let ids: Vec<String> = {
            let apps = self.apps.borrow();
            let mut out: Vec<String> = vec![];
            for id in v.as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
                if apps.iter().any(|a| a.id == id) && !out.iter().any(|o| o == id) {
                    out.push(id.to_string());
                }
            }
            out.truncate(if desk { 8 } else { 14 });
            out
        };
        {
            let mut c = self.cfg.borrow_mut();
            if !desk {
                // the pinned apps swap places among themselves; the others stay where they are
                let mut next = ids.iter().cloned();
                let order = std::mem::take(&mut c.order);
                c.order = order.into_iter().filter_map(|o| if ids.contains(&o) { next.next() } else { Some(o) }).collect();
                // newly pinned apps follow the other pinned ones
                if let Some(i) = c.order.iter().rposition(|o| ids.contains(o)) {
                    c.order.splice(i + 1..i + 1, next);
                }
            }
            *(if desk { &mut c.desk } else { &mut c.pins }) = ids;
        }
        self.save();
        self.send_all();
    }

    /// The icons of the bar, after one was dragged.
    fn set_order(&self, v: &Value) {
        let mut ids: Vec<String> = v.as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(String::from).collect();
        {
            let mut c = self.cfg.borrow_mut();
            let at = |id: &String| ids.iter().position(|o| o == id).unwrap_or(usize::MAX);
            c.pins.sort_by_key(at);
            // apps that are closed now come back last, in their old order
            let rest: Vec<String> = c.order.iter().filter(|o| !ids.contains(o)).cloned().collect();
            ids.extend(rest);
            ids.truncate(100);
            c.order = ids;
        }
        self.save();
        self.send_all();
    }

    pub unsafe fn toggle(&self, kind: usize, mon: usize) {
        if self.open.get() == kind && self.at.get() == mon {
            self.close(true)
        } else {
            self.go(mon);
            self.show(kind)
        }
    }

    /// From a shortcut: closes the panel wherever it is, or opens it on the display in use.
    pub unsafe fn toggle_here(&self, kind: usize) {
        self.toggle(kind, if self.open.get() == kind { self.at.get() } else { self.mon_here() });
    }

    unsafe fn launch(&self, id: &str) {
        if self.apps.borrow().iter().any(|a| a.id == id) {
            self.fly_launch(id);
            sys::open(&format!("shell:AppsFolder\\{id}"));
        } else {
            sys::open(id);
        }
    }

    unsafe fn task_click(&self, id: &str, mon: usize) {
        let wins = self.tasks.borrow().iter().find(|t| t.id == id).map(|t| t.wins.clone()).unwrap_or_default();
        if wins.is_empty() {
            return self.launch(id);
        }
        let fg = self.fly_stop().unwrap_or(GetForegroundWindow().0 as isize);
        match wins.iter().position(|w| *w == fg) {
            Some(_) if wins.len() == 1 => self.fly_minimize(fg),
            Some(i) => self.fly_open(wins[(i + 1) % wins.len()]),
            // a window on this display first
            None => self.fly_open(*wins.iter().find(|w| self.mon_of(HWND(**w as _)) == mon).unwrap_or(&wins[0])),
        }
    }

    unsafe fn menu(&self, kind: usize, id: &str, mon: usize) {
        self.peek_close();
        let Ok(m) = CreatePopupMenu() else { return };
        let add = |n: usize, t: &str, checked: bool| {
            let _ = AppendMenuW(m, if checked { MF_CHECKED } else { MF_STRING }, n, &HSTRING::from(t));
        };
        let sep = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        };
        let pinned = self.cfg.borrow().pins.iter().any(|p| p == id);
        let on_desk = self.cfg.borrow().desk.iter().any(|p| p == id);
        let known = self.apps.borrow().iter().any(|a| a.id == id);
        let wins = self.tasks.borrow().iter().find(|t| t.id == id).map(|t| t.wins.clone()).unwrap_or_default();
        if !id.is_empty() {
            add(1, if wins.is_empty() { self.tr("Deschide", "Open") } else { self.tr("Deschide o fereastră nouă", "Open a new window") }, false);
            if known {
                add(2, if pinned { self.tr("Scoate de pe bară", "Unpin from the bar") } else { self.tr("Pune pe bară", "Pin to the bar") }, false);
                add(3, if on_desk { self.tr("Scoate de pe desktop", "Remove from the desktop") } else { self.tr("Pune pe desktop", "Add to the desktop") }, false);
                if let Ok(sub) = CreatePopupMenu() {
                    let auto = self.apps.borrow().iter().find(|a| a.id == id).map(|a| a.cat.clone()).unwrap_or_default();
                    let now = self.cfg.borrow().cats.get(id).cloned().unwrap_or(auto);
                    for (i, c) in cats::ALL.iter().enumerate() {
                        let _ = AppendMenuW(sub, if now == *c { MF_CHECKED } else { MF_STRING }, 100 + i, &HSTRING::from(if self.en() { cats::EN[i] } else { *c }));
                    }
                    let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(self.tr("Mută în categoria", "Move to category")));
                }
            }
            if !wins.is_empty() {
                sep();
                add(4, self.tr("Închide aplicația", "Close app"), false);
                if !sys::processes(&wins).is_empty() {
                    add(5, self.tr("Oprește forțat", "End task"), false);
                }
            }
        } else {
            add(14, self.tr("Personalizează BlurDesk…", "Customize BlurDesk…"), false);
            sep();
            add(10, self.tr("Iconițe pe desktop", "Desktop icons"), !self.cfg.borrow().hide_desk);
            add(11, self.tr("Pornește odată cu Windows", "Start with Windows"), sys::autostart());
            add(12, self.tr("Manager de activități", "Task Manager"), false);
            sep();
            add(13, self.tr("Ieșire (revine bara Windows)", "Exit (brings the Windows taskbar back)"), false);
        }
        let on = &self.mons[mon];
        let owner = if kind == BAR || kind == DESK { on.bar } else { self.panel };
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        if kind == BAR {
            p.y = on.screen.mon.bottom - on.screen.bar_h;
        }
        let _ = SetForegroundWindow(owner);
        let align = if kind == BAR { TPM_BOTTOMALIGN } else { TPM_TOPALIGN };
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | align, p.x, p.y, None, owner, None);
        let _ = DestroyMenu(m);
        let flip = |v: &mut Vec<String>, max: usize| match v.iter().position(|x| x == id) {
            Some(i) => {
                v.remove(i);
            }
            None => {
                v.push(id.to_string());
                if v.len() > max {
                    v.remove(0);
                }
            }
        };
        match r.0 {
            1 => {
                if !self.floating() {
                    self.close(false);
                }
                self.launch(id);
            }
            2 => flip(&mut self.cfg.borrow_mut().pins, 14),
            3 => flip(&mut self.cfg.borrow_mut().desk, 8),
            4 => {
                for w in wins {
                    let _ = PostMessageW(Some(HWND(w as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            5 => sys::end_task(&wins),
            10 => {
                let hidden = self.cfg.borrow().hide_desk;
                self.set_prefs(&json!({"desk": hidden}));
            }
            11 => self.set_prefs(&json!({"autostart": !sys::autostart()})),
            12 => sys::open("taskmgr.exe"),
            13 => PostQuitMessage(0),
            14 => {
                self.go(mon);
                self.show(SETTINGS);
            }
            n if n >= 100 => {
                self.cfg.borrow_mut().cats.insert(id.to_string(), cats::ALL[n as usize - 100].to_string());
            }
            _ => {}
        }
        if r.0 == 2 || r.0 == 3 || r.0 >= 100 {
            self.save();
            self.send_all();
        }
        self.focus();
    }

    pub unsafe fn on_web(&self, kind: usize, s: &str) {
        let Ok(v) = serde_json::from_str::<Value>(s) else { return };
        let id = v["id"].as_str().unwrap_or("");
        if v["t"] == "ready" {
            self.send_prefs(kind);
        }
        // which display the message comes from
        let (kind, mon) = match kind {
            BAR | DESK => (kind, 0),
            PEEK => (kind, self.peek.borrow().mon),
            k if k > SETTINGS => (BAR, k - SETTINGS),
            k => (k, self.at.get()),
        };
        match v["t"].as_str().unwrap_or("") {
            "ready" if kind == BAR => {
                self.last_tasks.borrow_mut().clear();
                self.last_status.borrow_mut().clear();
                self.ticks.set(0);
                self.tick();
            }
            "ready" if kind == QUICK => {
                self.last_status.borrow_mut().clear();
                self.ticks.set(0);
                radio::update(self.bar, None);
            }
            "ready" if kind == PEEK => {}
            "ready" => {
                self.send_apps(kind);
                if kind == SETTINGS && self.setup.get() {
                    self.show(SETTINGS);
                }
            }
            "set" => self.set_prefs(&v["p"]),
            "pins" | "desk" => self.set_list(&v["list"], v["t"] == "desk"),
            "settings" => self.show(SETTINGS),
            "setup" => self.setup_page(true),
            "setupdone" => {
                self.cfg.borrow_mut().setup_done = true;
                self.save();
                self.close(true);
            }
            "reset" => {
                let lang = if self.en() { "en" } else { "ro" };
                self.cfg.borrow_mut().prefs = crate::prefs::Prefs {
                    lang: lang.into(),
                    ..Default::default()
                };
                self.dirty.set(true);
                self.apply_prefs();
            }
            // while a new shortcut is recorded, the old ones must not trigger anything
            "keys" => {
                self.bind_keys(id == "on");
                self.send_prefs(kind);
            }
            "drag" if self.pressed.get().is_some() => {
                let r = self.views.borrow().get(SETTINGS).map(|v| v.rect);
                self.drag.set(self.pressed.get().zip(r));
                // the whole screen is needed while the window moves
                SetWindowRgn(self.panel, None, true);
            }
            "folder" => sys::open(&crate::data_dir().to_string_lossy()),
            "quit" => PostQuitMessage(0),
            "layout" => {
                let g = |k: &str| v[k].as_f64().unwrap_or(0.0) as i32;
                self.mons[mon].buttons.set((g("apps"), g("search")));
                if mon != self.at.get() {
                    return;
                }
                if let Some(s) = self.views.borrow_mut().get_mut(SEARCH) {
                    let w = s.rect.right - s.rect.left;
                    if self.open.get() != SEARCH {
                        s.rect.left = (g("search") - w / 2).max(12);
                        s.rect.right = s.rect.left + w;
                    }
                }
                self.place_drawer();
            }
            "toggle" => self.toggle(match id {
                "search" => SEARCH,
                "quick" => QUICK,
                _ => DRAWER,
            }, mon),
            "vol" => sys::set_volume(v["v"].as_u64().unwrap_or(0) as u32),
            "mute" => sys::set_mute(v["v"].as_u64() == Some(1)),
            "bright" => sys::set_brightness(v["v"].as_u64().unwrap_or(50) as u32),
            "radio" => radio::update(self.bar, Some((id, v["v"].as_u64() == Some(1)))),
            "close" => self.close(true),
            "launch" => {
                if !self.floating() {
                    self.close(false);
                }
                self.launch(id);
            }
            "task" => {
                self.peek_close();
                self.leave_panel();
                self.task_click(id, mon);
            }
            "unpeek" => self.peek_close(),
            "order" => self.set_order(&v["list"]),
            "peek" => self.peek_open(id, v["x"].as_f64().unwrap_or(0.0) as i32, v["w"].as_f64().unwrap_or(40.0) as i32, mon),
            "warm" => self.peek_warm(mon),
            "win" => self.peek_pick(id, false),
            "winclose" => self.peek_pick(id, true),
            "menu" => self.menu(kind, id, mon),
            "sys" => {
                self.leave_panel();
                match id {
                    "recents" => sys::chord(&[VK_LWIN, VK_TAB]),
                    "home" => sys::chord(&[VK_LWIN, VK_D]),
                    "back" => sys::chord(&[VK_MENU, VK_LEFT]),
                    "clock" => sys::chord(&[VK_LWIN, VK_N]),
                    "tray" => {
                        // focus the Windows notification area, then open the hidden icons
                        sys::chord(&[VK_LWIN, VK_B]);
                        std::thread::spawn(|| {
                            std::thread::sleep(std::time::Duration::from_millis(140));
                            sys::chord(&[VK_RETURN]);
                        });
                    }
                    _ => {}
                }
            }
            "log" => log(id),
            _ => {}
        }
    }

    pub unsafe fn mouse(&self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
        let mut p = POINT {
            x: (lp.0 & 0xffff) as i16 as i32,
            y: ((lp.0 >> 16) & 0xffff) as i16 as i32,
        };
        if msg == WM_LBUTTONUP {
            let mut s = p;
            let _ = ClientToScreen(hwnd, &mut s);
            self.tap.set(Some((std::time::Instant::now(), s)));
        }
        let wheel = msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL;
        if wheel {
            let _ = ScreenToClient(hwnd, &mut p);
        }
        if hwnd == self.peekw {
            let o = self.peek.borrow().origin;
            p.x += o.0;
            p.y += o.1;
        }
        let k = self.view_of(hwnd);
        if hwnd == self.panel && k == 0 {
            return;
        }
        let down = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
        let (comp, r) = match self.views.borrow().get(k) {
            Some(v) => (v.comp.clone(), v.rect),
            None => return,
        };
        if msg == WM_MOUSELEAVE {
            self.tracking.set(false);
            let _ = comp.SendMouseInput(
                COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                0,
                POINT::default(),
            );
            return;
        }
        if down && (hwnd == self.panel || hwnd == self.peekw) && !PtInRect(&r, p).as_bool() {
            if hwnd == self.peekw {
                self.peek_close();
            } else if !self.floating() {
                self.close(true);
            }
            return;
        }
        if !self.tracking.replace(true) {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut t);
        }
        if hwnd == self.panel {
            match msg {
                WM_LBUTTONDOWN => self.pressed.set(Some(p)),
                WM_LBUTTONUP => {
                    self.pressed.set(None);
                    self.drag_to(p, true);
                }
                WM_MOUSEMOVE if self.drag.get().is_some() => return self.drag_to(p, wp.0 & 1 == 0),
                _ => {}
            }
        }
        if down {
            SetCapture(hwnd);
        } else if matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
            let _ = ReleaseCapture();
        }
        let data = if wheel { ((wp.0 >> 16) as u16 as i16) as i32 as u32 } else { 0 };
        let q = POINT {
            x: p.x - r.left,
            y: p.y - r.top,
        };
        let keys = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS((wp.0 & 0xffff) as i32);
        let _ = comp.SendMouseInput(COREWEBVIEW2_MOUSE_EVENT_KIND(msg as i32), keys, data, q);
    }

    pub fn view_of(&self, hwnd: HWND) -> usize {
        if hwnd == self.panel {
            self.open.get()
        } else if hwnd == self.peekw {
            PEEK
        } else if hwnd == self.desk {
            DESK
        } else {
            App::bar_view(self.mons.iter().position(|m| m.bar == hwnd).unwrap_or(0))
        }
    }
}
