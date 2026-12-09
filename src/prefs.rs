//! User preferences: what the settings page edits, and how changes are applied live.
use crate::{log, rgba, sys, App, BAR, DRAWER, PEEK, QUICK, SEARCH, SETTINGS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use windows::Win32::Foundation::RECT;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Color;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Prefs {
    /// "ro", "en" or "auto" (follows Windows)
    pub lang: String,
    /// window previews: "hover", "hold" or "off"
    pub peek: String,
    /// milliseconds of hovering before the previews appear
    pub peek_delay: u32,
    /// glass colour, its strength (% of the default), blur radius and saturation (%)
    pub tint: String,
    pub dim: u32,
    pub blur: u32,
    pub saturation: u32,
    pub accent: String,
    /// panel corner roundness (%), icon corner radius (%), bar icon size (% of the bar)
    pub round: u32,
    pub shape: u32,
    pub icons: u32,
    /// "center" or "left"
    pub align: String,
    /// a bar on every display, or only on the primary one
    pub all_screens: bool,
    pub nav: bool,
    pub search_btn: bool,
    pub tray: bool,
    pub date: bool,
    pub seconds: bool,
    pub h24: bool,
    pub anim: bool,
    /// windows fly out of their icon and back
    pub fly: bool,
    pub speed: u32,
    /// app drawer size (%) and icons per row
    pub drawer: u32,
    pub columns: u32,
    pub engine: String,
    pub key_apps: String,
    pub key_search: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            lang: "auto".into(),
            peek: "hover".into(),
            peek_delay: 50,
            tint: "#161823".into(),
            dim: 100,
            blur: 5,
            saturation: 130,
            accent: "#3e7bfa".into(),
            round: 100,
            shape: 34,
            icons: 58,
            align: "center".into(),
            all_screens: true,
            nav: true,
            search_btn: true,
            tray: true,
            date: true,
            seconds: false,
            h24: true,
            anim: true,
            fly: true,
            speed: 100,
            drawer: 100,
            columns: 8,
            engine: "google".into(),
            key_apps: "Ctrl+Alt+D".into(),
            key_search: "Ctrl+Alt+F".into(),
        }
    }
}

fn color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((p(0)?, p(2)?, p(4)?))
}

/// "Ctrl+Alt+D" -> modifiers and virtual key. Plain keys are refused, except F1–F24.
pub fn parse_key(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let (mut m, mut key) = (HOT_KEY_MODIFIERS(0), None);
    for p in s.split('+') {
        let p = p.trim().to_ascii_uppercase();
        match p.as_str() {
            "CTRL" => m |= MOD_CONTROL,
            "ALT" => m |= MOD_ALT,
            "SHIFT" => m |= MOD_SHIFT,
            "SPACE" => key = Some(0x20),
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => key = Some(k.as_bytes()[0] as u32),
            k => {
                let n: u32 = k.strip_prefix('F')?.parse().ok().filter(|n| (1..=24).contains(n))?;
                key = Some(0x6F + n);
            }
        }
    }
    let key = key?;
    let strong = m.contains(MOD_CONTROL) || m.contains(MOD_ALT) || (0x70..=0x87).contains(&key);
    strong.then_some((m, key))
}

impl Prefs {
    /// Brings hand-edited or outdated values back into the supported range.
    pub fn checked(mut self) -> Self {
        let d = Prefs::default();
        let one_of = |v: &mut String, all: &[&str], def: &str| {
            if !all.contains(&v.as_str()) {
                *v = def.into();
            }
        };
        one_of(&mut self.lang, &["auto", "ro", "en"], &d.lang);
        one_of(&mut self.peek, &["hover", "hold", "off"], &d.peek);
        one_of(&mut self.align, &["center", "left"], &d.align);
        one_of(&mut self.engine, &["google", "bing", "duckduckgo"], &d.engine);
        if color(&self.tint).is_none() {
            self.tint = d.tint;
        }
        if color(&self.accent).is_none() {
            self.accent = d.accent;
        }
        for (v, lo, hi) in [
            (&mut self.peek_delay, 0, 1000),
            (&mut self.dim, 30, 180),
            (&mut self.blur, 1, 12),
            (&mut self.saturation, 0, 250),
            (&mut self.round, 0, 160),
            (&mut self.shape, 0, 50),
            (&mut self.icons, 44, 72),
            (&mut self.speed, 50, 200),
            (&mut self.drawer, 75, 130),
            (&mut self.columns, 6, 10),
        ] {
            *v = (*v).clamp(lo, hi);
        }
        for k in [&mut self.key_apps, &mut self.key_search] {
            if parse_key(k).is_none() {
                k.clear();
            }
        }
        self
    }

    pub fn tint_rgb(&self) -> (u8, u8, u8) {
        color(&self.tint).unwrap_or_default()
    }

    fn glass(&self, kind: usize) -> Color {
        let (r, g, b) = self.tint_rgb();
        let base = match kind {
            k if k == BAR || k > SETTINGS => 84,
            DRAWER => 138,
            SEARCH => 172,
            QUICK => 160,
            PEEK => 150,
            _ => 185,
        };
        rgba((base * self.dim / 100).min(250) as u8, r, g, b)
    }
}

impl App {
    pub fn en(&self) -> bool {
        match self.cfg.borrow().prefs.lang.as_str() {
            "ro" => false,
            "en" => true,
            _ => unsafe { GetUserDefaultUILanguage() & 0x3ff != 0x18 },
        }
    }

    /// Text for the native menus.
    pub fn tr(&self, ro: &'static str, en: &'static str) -> &'static str {
        if self.en() {
            en
        } else {
            ro
        }
    }

    /// An animation length, scaled by the chosen speed.
    pub fn pace(&self, ms: i64) -> i64 {
        let c = self.cfg.borrow();
        if c.prefs.anim {
            ms * 100 / c.prefs.speed as i64
        } else {
            // zero-length key frame animations are refused
            1
        }
    }

    pub fn send_prefs(&self, kind: usize) {
        let mut v = serde_json::to_value(&self.cfg.borrow().prefs).unwrap_or_default();
        v["lang"] = json!(if self.en() { "en" } else { "ro" });
        v["desk"] = json!(!self.cfg.borrow().hide_desk);
        v["autostart"] = json!(sys::autostart());
        let e = self.key_err.get();
        v["key_err"] = json!([e.0, e.1]);
        self.post(kind, &json!({"t": "prefs", "p": v, "version": env!("CARGO_PKG_VERSION")}));
    }

    pub unsafe fn set_prefs(&self, patch: &Value) {
        let Some(patch) = patch.as_object() else { return };
        let old = self.cfg.borrow().prefs.clone();
        let mut all = serde_json::to_value(&old).unwrap_or_default();
        for (k, v) in patch {
            match (k.as_str(), v.as_bool()) {
                ("desk", Some(on)) => self.cfg.borrow_mut().hide_desk = !on,
                ("autostart", Some(on)) => sys::set_autostart(on),
                _ => {
                    if let Some(slot) = all.get_mut(k) {
                        *slot = v.clone();
                    }
                }
            }
        }
        match serde_json::from_value::<Prefs>(all) {
            Ok(p) => self.cfg.borrow_mut().prefs = p.checked(),
            Err(e) => log(format!("settings: {e}")),
        }
        self.dirty.set(true);
        self.apply_prefs();
    }

    /// Pushes the current preferences to every window, without a restart.
    pub unsafe fn apply_prefs(&self) {
        self.place_drawer();
        self.restyle();
        {
            let p = &self.cfg.borrow().prefs;
            for b in self.mons.iter().flat_map(|m| [&m.bar_bg, &m.panel_bg]) {
                b.tune(p.blur as usize, p.saturation as f32 / 100.0);
            }
        }
        // always behind the open windows, right above the desktop
        let show = if self.cfg.borrow().hide_desk { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        let _ = SetWindowPos(self.desk, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | show);
        self.bind_keys(true);
        let n = self.views.borrow().len();
        for k in 0..n {
            self.send_prefs(k);
        }
    }

    /// Glass colours and rounded corners.
    pub unsafe fn restyle(&self) {
        let p = self.cfg.borrow().prefs.clone();
        for (kind, v) in self.views.borrow().iter().enumerate() {
            let w = (v.rect.right - v.rect.left) as f32;
            let r = match kind {
                DRAWER => w * 0.028,
                SEARCH => w * 0.05,
                QUICK => w * 0.07,
                PEEK => 18.0 * self.peek_screen().dpi() as f32 / 96.0,
                SETTINGS => w * 0.03,
                _ => 0.0,
            };
            if let Err(e) = v.restyle(p.glass(kind), r * p.round as f32 / 100.0) {
                log(format!("style: {e}"));
            }
        }
    }

    pub unsafe fn place_drawer(&self) {
        if self.open.get() == DRAWER {
            return;
        }
        let (size, left) = {
            let c = self.cfg.borrow();
            (c.prefs.drawer as i32, c.prefs.align == "left")
        };
        let rect = self.drawer_rect(size, left);
        if let Some(v) = self.views.borrow_mut().get_mut(DRAWER) {
            if v.rect != rect {
                let _ = v.resize(rect);
            }
        }
    }

    /// The drawer keeps the 386:353 proportions of the original design.
    pub fn drawer_rect(&self, size: i32, at_left: bool) -> RECT {
        let (sw, ph) = self.screen().size();
        let gap = (ph + self.screen().bar_h) * 12 / 1000;
        let (w, h) = crate::fit(sw * 41 / 100 * size / 100, 386, 353, ph - 2 * gap);
        let left = if at_left { gap } else { (sw - w) / 2 };
        RECT { left, top: ph - gap - h, right: left + w, bottom: ph - gap }
    }

    /// Registers the global shortcuts (or releases them while a new one is being recorded).
    pub unsafe fn bind_keys(&self, on: bool) {
        let keys = {
            let c = self.cfg.borrow();
            if on {
                [c.prefs.key_apps.clone(), c.prefs.key_search.clone()]
            } else {
                Default::default()
            }
        };
        if *self.keys.borrow() == keys {
            return;
        }
        let mut bad = [false; 2];
        for (i, k) in keys.iter().enumerate() {
            let id = i as i32 + 1;
            let _ = UnregisterHotKey(Some(self.bar), id);
            if let Some((m, vk)) = parse_key(k) {
                bad[i] = RegisterHotKey(Some(self.bar), id, m | MOD_NOREPEAT, vk).is_err();
                if bad[i] {
                    log(format!("shortcut {k} is already used by another app"));
                }
            }
        }
        self.key_err.set((bad[0], bad[1]));
        *self.keys.borrow_mut() = keys;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts() {
        assert_eq!(parse_key("Ctrl+Alt+D"), Some((MOD_CONTROL | MOD_ALT, 'D' as u32)));
        assert_eq!(parse_key("F5"), Some((HOT_KEY_MODIFIERS(0), 0x74)));
        assert_eq!(parse_key("Alt+Space"), Some((MOD_ALT, 0x20)));
        for bad in ["", "D", "Shift+D", "Ctrl+", "Ctrl+Alt", "F25", "Ctrl+É"] {
            assert_eq!(parse_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn bad_values_are_repaired() {
        let p: Prefs = serde_json::from_str(r##"{"tint":"red","blur":99,"peek":"x","key_apps":"D","accent":"#12ab9f"}"##).unwrap();
        let p = p.checked();
        assert_eq!((p.tint.as_str(), p.blur, p.peek.as_str()), ("#161823", 12, "hover"));
        assert_eq!((p.key_apps.as_str(), p.accent.as_str()), ("", "#12ab9f"));
    }

    #[test]
    fn colours() {
        assert_eq!(color("#0a10ff"), Some((10, 16, 255)));
        assert_eq!(color("#ăăă"), None);
        assert_eq!(color("0a10ff"), None);
    }
}
