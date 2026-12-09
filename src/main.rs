#![windows_subsystem = "windows"]
//! BlurDesk: a One UI / DeX style taskbar, app drawer and search for Windows, with real blur.
mod apps;
mod blur;
mod cats;
mod fly;
mod panel;
mod peek;
mod prefs;
mod radio;
mod screens;
mod sys;
mod view;

use apps::AppInfo;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use screens::{screens, Mon};
use view::{Glass, View};
use windows::core::{w, Interface, Result, BOOL, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

pub const MSG_WEB: u32 = WM_APP + 1;
const MSG_APPS: u32 = WM_APP + 2;
const MSG_CMD: u32 = WM_APP + 3;
pub const MSG_RADIO: u32 = WM_APP + 4;
pub const MSG_FRAME: u32 = WM_APP + 5;
const T_TICK: usize = 1;
pub const T_HIDE: usize = 2;
pub const T_PEEK: usize = 3;
pub const T_WATCH: usize = 4;
const CLASS: PCWSTR = w!("BlurDeskWindow");

pub const BAR: usize = 0;
pub const DRAWER: usize = 1;
pub const SEARCH: usize = 2;
pub const DESK: usize = 3;
pub const QUICK: usize = 4;
pub const PEEK: usize = 5;
pub const SETTINGS: usize = 6;
const PAGES: [&str; 7] = ["bar", "drawer", "search", "desk", "quick", "peek", "settings"];

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Config {
    pub pins: Vec<String>,
    pub desk: Vec<String>,
    /// bar order after icons were dragged, running apps included
    pub order: Vec<String>,
    /// the row of apps on the desktop, off unless turned on in the settings
    pub show_desk: bool,
    /// manual moves: app -> category
    pub cats: HashMap<String, String>,
    seeded: bool,
    /// the welcome setup was completed or skipped
    pub setup_done: bool,
    pub prefs: prefs::Prefs,
}

pub struct Task {
    pub id: String,
    name: String,
    icon: String,
    full: bool,
    pub wins: Vec<isize>,
}

pub struct App {
    pub c: Compositor,
    /// the displays, the primary one first
    pub mons: Vec<Mon>,
    /// the display the panels are on
    pub at: Cell<usize>,
    /// the bar of the primary display; it also gets the timers and messages
    pub bar: HWND,
    pub panel: HWND,
    pub desk: HWND,
    /// the small window of the previews; it never takes focus
    pub peekw: HWND,
    pub peek_root: ContainerVisual,
    /// covers all displays while a window flies; clicks go through it
    pub fx: HWND,
    pub fx_root: ContainerVisual,
    pub fx_at: (i32, i32),
    pub fly: RefCell<Option<fly::Fly>>,
    pub gpu: blur::Gpu,
    /// pictures of the windows minimized last
    pub shots: RefCell<Vec<(isize, fly::Cloth)>>,
    /// the last click
    pub tap: Cell<Option<(std::time::Instant, POINT)>>,
    /// last position of every window and every app
    pub seen: RefCell<HashMap<isize, RECT>>,
    pub homes: RefCell<HashMap<String, RECT>>,
    _targets: Vec<DesktopWindowTarget>,
    pub views: RefCell<Vec<View>>,
    /// 0 = nothing open, otherwise DRAWER / SEARCH / QUICK / SETTINGS
    pub open: Cell<usize>,
    pub prev_fg: Cell<isize>,
    pub queue: RefCell<Vec<(usize, String)>>,
    pub cfg: RefCell<Config>,
    pub apps: RefCell<Vec<AppInfo>>,
    rx: RefCell<Option<mpsc::Receiver<(Vec<AppInfo>, bool)>>>,
    cache: RefCell<HashMap<isize, sys::Win>>,
    exe_icons: RefCell<HashMap<String, (String, bool)>>,
    pub tasks: RefCell<Vec<Task>>,
    pub last_tasks: RefCell<String>,
    pub last_status: RefCell<String>,
    pub ticks: Cell<u32>,
    pub tracking: Cell<bool>,
    pub peek: RefCell<peek::Peek>,
    /// the shortcuts registered now, and which of them are taken by other apps
    pub keys: RefCell<[String; 2]>,
    pub key_err: Cell<(bool, bool)>,
    /// where the left button went down in the panel window, and the settings window being dragged from there
    pub pressed: Cell<Option<POINT>>,
    pub drag: Cell<Option<(POINT, RECT)>>,
    /// changed settings, not yet written to disk
    pub dirty: Cell<bool>,
    /// the settings view currently shows the welcome setup
    pub setup: Cell<bool>,
}

static mut APP: *const App = std::ptr::null();
pub fn app() -> Option<&'static App> {
    unsafe { APP.as_ref() }
}

pub fn data_dir() -> PathBuf {
    let d = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("BlurDesk");
    let _ = std::fs::create_dir_all(d.join("ui").join("icons"));
    d
}

pub fn log(s: impl std::fmt::Display) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("log.txt")) {
        let _ = writeln!(f, "{s}");
    }
}

pub fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
pub fn rgba(a: u8, r: u8, g: u8, b: u8) -> Color {
    Color { A: a, R: r, G: g, B: b }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(|s| s.as_str()).unwrap_or("");
    if arg(0) == "--guard" {
        return sys::guard(arg(1).parse().unwrap_or(0));
    }
    unsafe {
        if arg(0) == "--wait" {
            if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, arg(1).parse().unwrap_or(0)) {
                WaitForSingleObject(p, 5000);
            }
        }
        // already running: pass the command to that instance
        let _m = CreateMutexW(None, true, w!("BlurDeskSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cmd = match arg(0) {
                "--quit" => 0,
                "--search" => SEARCH,
                "--quick" => QUICK,
                "--settings" => SETTINGS,
                _ => DRAWER,
            };
            if let Ok(h) = FindWindowW(CLASS, w!("BlurDesk bar")) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), MSG_CMD, WPARAM(cmd), LPARAM(0));
            }
            return;
        }
        if arg(0) == "--quit" {
            return sys::show_taskbar();
        }
    }
    let _ = std::fs::remove_file(data_dir().join("log.txt"));
    std::panic::set_hook(Box::new(|i| log(format!("panic: {i}"))));
    if let Err(e) = unsafe { run() } {
        log(format!("error: {e:?}"));
        sys::show_taskbar();
        unsafe {
            MessageBoxW(None, &HSTRING::from(format!("BlurDesk could not start.\n\n{e}")), w!("BlurDesk"), MB_ICONERROR);
        }
    }
}

unsafe fn make_window(title: PCWSTR, r: RECT, topmost: bool, activate: bool) -> Result<HWND> {
    let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW;
    if topmost {
        ex |= WS_EX_TOPMOST;
    }
    if !activate {
        ex |= WS_EX_NOACTIVATE;
    }
    let inst = GetModuleHandleW(None)?;
    let h = CreateWindowExW(
        ex,
        CLASS,
        title,
        WS_POPUP,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        None,
        None,
        Some(inst.into()),
        None,
    )?;
    let on = BOOL(1);
    let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as _, 4);
    Ok(h)
}

pub fn fit(w: i32, rw: i32, rh: i32, max_h: i32) -> (i32, i32) {
    let h = w * rh / rw;
    if h > max_h {
        (max_h * rw / rh, max_h)
    } else {
        (w, h)
    }
}

fn load_config(dir: &std::path::Path) -> Config {
    let file = dir.join("config.json");
    let Ok(b) = std::fs::read(&file) else { return Config::default() };
    let mut c: Config = match serde_json::from_slice(&b) {
        Ok(c) => c,
        Err(e) => {
            log(format!("config.json: {e}; kept as config.broken.json"));
            let _ = std::fs::rename(&file, dir.join("config.broken.json"));
            return Config::default();
        }
    };
    // version 0.1 was Romanian only
    if c.seeded && serde_json::from_slice::<Value>(&b).is_ok_and(|v| v.get("prefs").is_none()) {
        c.prefs.lang = "ro".into();
    }
    c.prefs = c.prefs.checked();
    c
}

unsafe fn run() -> Result<()> {
    // when the computer starts, many programs load at once and the bar should not wait for them
    let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    OleInitialize(None)?;
    let _dq = CreateDispatcherQueueController(DispatcherQueueOptions {
        dwSize: size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_NONE,
    })?;
    // dark native menus
    if let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) {
        if let Some(f) = GetProcAddress(ux, PCSTR(135 as *const u8)) {
            let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(2);
        }
    }
    let dir = data_dir();
    for (n, t) in [
        ("bar.html", include_str!("../ui/bar.html")),
        ("drawer.html", include_str!("../ui/drawer.html")),
        ("search.html", include_str!("../ui/search.html")),
        ("desk.html", include_str!("../ui/desk.html")),
        ("quick.html", include_str!("../ui/quick.html")),
        ("peek.html", include_str!("../ui/peek.html")),
        ("settings.html", include_str!("../ui/settings.html")),
        ("setup.html", include_str!("../ui/setup.html")),
        ("controls.js", include_str!("../ui/controls.js")),
        ("controls.css", include_str!("../ui/controls.css")),
        ("i18n.js", include_str!("../ui/i18n.js")),
        ("common.js", include_str!("../ui/common.js")),
        ("common.css", include_str!("../ui/common.css")),
    ] {
        let _ = std::fs::write(dir.join("ui").join(n), t);
    }
    let cfg = load_config(&dir);
    let setup = !cfg.setup_done;

    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: GetModuleHandleW(None)?.into(),
        lpszClassName: CLASS,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    });
    let list = screens();
    let sc = &list[0];
    let m = sc.mon;
    let (sw, sh) = (m.right - m.left, m.bottom - m.top);
    let panel = make_window(
        w!("BlurDesk panel"),
        RECT {
            bottom: m.bottom - sc.bar_h,
            ..m
        },
        true,
        true,
    )?;
    // the desktop row
    let (dw, dh) = (sw * 54 / 100, sh * 115 / 1000);
    let dx = m.left + (sw - dw) / 2;
    let dy = m.bottom - sc.bar_h - dh - sh * 25 / 1000;
    let desk = make_window(
        w!("BlurDesk desk"),
        RECT {
            left: dx,
            top: dy,
            right: dx + dw,
            bottom: dy + dh,
        },
        false,
        false,
    )?;
    let peekw = make_window(w!("BlurDesk peek"), RECT { bottom: m.top + 10, ..m }, true, false)?;
    if let Ok(pm) = FindWindowW(w!("Progman"), None) {
        SetWindowLongPtrW(desk, GWLP_HWNDPARENT, pm.0 as isize);
    }

    let c = Compositor::new()?;
    let interop: ICompositorDesktopInterop = c.cast()?;
    let mut targets = vec![];
    let mut roots = vec![];
    let gpu = blur::Gpu::new(&c)?;
    let mut mons = vec![];
    for (i, sc) in list.into_iter().enumerate() {
        let (m, top) = (sc.mon, sc.mon.bottom - sc.bar_h);
        let name = HSTRING::from(if i == 0 { "BlurDesk bar".to_string() } else { format!("BlurDesk bar {}", i + 1) });
        let bar = make_window(PCWSTR(name.as_ptr()), RECT { top, ..m }, true, false)?;
        // the bar takes its colours from the strip right above it
        let bar_bg = blur::Backdrop::new(&c, &gpu, RECT { top: top - sc.bar_h, bottom: top, ..m })?;
        let panel_bg = blur::Backdrop::new(&c, &gpu, RECT { bottom: top, ..m })?;
        mons.push(Mon::new(sc, bar, bar_bg, panel_bg));
    }
    let bar = mons[0].bar;
    let all = mons.iter().map(|m| m.screen.mon).fold(m, |a, b| RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    });
    let fx = make_window(w!("BlurDesk fx"), all, true, false)?;
    let ex = GetWindowLongPtrW(fx, GWL_EXSTYLE) | (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize;
    SetWindowLongPtrW(fx, GWL_EXSTYLE, ex);
    SetLayeredWindowAttributes(fx, COLORREF(0), 255, LWA_ALPHA)?;
    for h in [panel, desk, peekw].into_iter().chain(mons.iter().map(|m| m.bar)).chain([fx]) {
        let t = interop.CreateDesktopWindowTarget(h, true)?;
        let r = c.CreateContainerVisual()?;
        r.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        t.SetRoot(&r)?;
        targets.push(t);
        roots.push(r);
    }

    let a: &'static App = Box::leak(Box::new(App {
        c: c.clone(),
        mons,
        at: Cell::new(0),
        bar,
        panel,
        desk,
        peekw,
        peek_root: roots[2].clone(),
        fx,
        fx_root: roots[roots.len() - 1].clone(),
        fx_at: (all.left, all.top),
        fly: Default::default(),
        gpu,
        shots: Default::default(),
        tap: Cell::new(None),
        seen: Default::default(),
        homes: Default::default(),
        _targets: targets,
        views: RefCell::new(vec![]),
        open: Cell::new(0),
        prev_fg: Cell::new(0),
        queue: Default::default(),
        cfg: RefCell::new(cfg),
        apps: Default::default(),
        rx: Default::default(),
        cache: Default::default(),
        exe_icons: Default::default(),
        tasks: Default::default(),
        last_tasks: Default::default(),
        last_status: Default::default(),
        ticks: Cell::new(0),
        tracking: Cell::new(false),
        peek: Default::default(),
        keys: Default::default(),
        key_err: Default::default(),
        pressed: Cell::new(None),
        drag: Cell::new(None),
        dirty: Cell::new(false),
        setup: Cell::new(setup),
    }));
    APP = a;

    let e = view::environment(&dir)?;
    let glass = |brush: &CompositionSurfaceBrush, size: (i32, i32), radius: f32, shadow| {
        // the colour is set by apply_prefs
        Some(Glass { brush: brush.clone(), size: v2(size.0 as f32, size.1 as f32), tint: rgba(0, 0, 0, 0), radius, shadow })
    };
    let first = &a.mons[0];
    let bar_parts = |i: usize| {
        let m = &a.mons[i];
        let size = (m.screen.size().0, m.screen.bar_h);
        let g = glass(&m.bar_bg.brush, size, 0.0, false);
        (App::bar_view(i), &roots[3 + i], m.bar, RECT { left: 0, top: 0, right: size.0, bottom: size.1 }, g, m.screen.dpi())
    };
    let mut parts = vec![bar_parts(0)];
    let rects = a.panel_rects();
    let dpi = first.screen.dpi();
    for kind in [DRAWER, SEARCH, DESK, QUICK, PEEK, SETTINGS] {
        // the previews are resized every time they open
        let find = if kind == PEEK { QUICK } else { kind };
        let rect = rects.iter().find(|r| r.0 == find).map(|r| r.1).unwrap_or(RECT { left: 0, top: 0, right: dw, bottom: dh });
        let (root, hwnd) = match kind {
            DESK => (&roots[1], desk),
            PEEK => (&roots[2], peekw),
            _ => (&roots[0], panel),
        };
        let w = (rect.right - rect.left) as f32;
        let radius = match kind {
            DRAWER => w * 0.028,
            SEARCH => w * 0.05,
            QUICK => w * 0.07,
            SETTINGS => w * 0.03,
            _ => 18.0 * dpi as f32 / 96.0,
        };
        let g = if kind == DESK { None } else { glass(&first.panel_bg.brush, first.screen.size(), radius, true) };
        parts.push((kind, root, hwnd, rect, g, dpi));
    }
    parts.extend((1..a.mons.len()).map(bar_parts));
    for (kind, parent, hwnd, rect, g, dpi) in parts {
        let v = view::create(&c, &e, parent, hwnd, kind, rect, g)?;
        v.zoom(dpi)?;
        if [DRAWER, SEARCH, QUICK, PEEK, SETTINGS].contains(&kind) {
            v.root.SetOpacity(0.0)?;
        }
        let web = v.web.clone();
        a.views.borrow_mut().push(v);
        let page = if kind == SETTINGS && setup { "setup" } else { PAGES.get(kind).unwrap_or(&"bar") };
        web.Navigate(&HSTRING::from(format!("https://blurdesk.example/{page}.html")))?;
    }
    a.apply_prefs();

    a.scan_apps();
    // the guard brings the Windows taskbar back if the app is killed
    let _ = std::process::Command::new(std::env::current_exe().unwrap_or_default())
        .args(["--guard", &std::process::id().to_string()])
        .spawn();
    if sys::autostart() {
        // the copy that starts with Windows follows the version in use
        sys::set_autostart(true);
    }
    a.update_bars();
    SetTimer(Some(bar), T_TICK, 350, None);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    for v in a.views.borrow().iter() {
        let _ = v.ctl.Close();
    }
    if a.dirty.get() {
        a.save();
    }
    sys::show_taskbar();
    Ok(())
}

impl App {
    pub fn post(&self, kind: usize, v: &Value) {
        let web = self.views.borrow().get(kind).map(|v| v.web.clone());
        if let Some(w) = web {
            unsafe {
                let _ = w.PostWebMessageAsJson(&HSTRING::from(v.to_string()));
            }
        }
    }

    fn scan_apps(&self) {
        let (tx, rx) = mpsc::channel();
        *self.rx.borrow_mut() = Some(rx);
        let bar = self.bar.0 as isize;
        std::thread::spawn(move || unsafe {
            let _ = OleInitialize(None);
            let send = |v: Vec<AppInfo>, done: bool| {
                let _ = tx.send((v, done));
                let _ = PostMessageW(Some(HWND(bar as _)), MSG_APPS, WPARAM(0), LPARAM(0));
            };
            match apps::scan(&data_dir().join("ui").join("icons"), |part| send(part, false)) {
                Ok(v) => send(v, true),
                Err(e) => log(format!("app scan: {e}")),
            }
        });
    }

    pub fn save(&self) {
        self.dirty.set(false);
        let _ = std::fs::write(
            data_dir().join("config.json"),
            serde_json::to_vec_pretty(&*self.cfg.borrow()).unwrap_or_default(),
        );
    }

    /// First start: copies the apps pinned to the Windows taskbar and fills the desktop row.
    fn seed(&self) {
        {
            let mut cfg = self.cfg.borrow_mut();
            let apps = self.apps.borrow();
            if cfg.seeded || apps.is_empty() {
                return;
            }
            let find = |n: &str| apps.iter().find(|a| a.name.eq_ignore_ascii_case(n)).map(|a| a.id.clone());
            let p = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
            let mut pins: Vec<String> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| find(&e.path().file_stem()?.to_string_lossy()))
                .take(8)
                .collect();
            if pins.is_empty() {
                pins = ["File Explorer", "Google Chrome", "Microsoft Edge"].iter().filter_map(|n| find(n)).collect();
            }
            if cfg.pins.is_empty() {
                cfg.pins = pins;
            }
            cfg.desk = [
                "Photos",
                "Fotografii",
                "Calendar",
                "Outlook",
                "File Explorer",
                "Settings",
                "Setări",
                "Notepad",
                "Google Chrome",
                "Microsoft Store",
                "Calculator",
                "Camera",
                "Cameră",
                "Spotify",
                "WhatsApp",
                "Microsoft Edge",
                "Paint",
            ]
            .iter()
            .filter_map(|n| find(n))
            .take(8)
            .collect();
            cfg.seeded = true;
        }
        self.save();
    }

    pub fn send_apps(&self, kind: usize) {
        let m = {
            let c = self.cfg.borrow();
            let mut apps = self.apps.borrow().clone();
            for a in &mut apps {
                if let Some(cat) = c.cats.get(&a.id) {
                    a.cat = cat.clone();
                }
            }
            json!({"t": "apps", "apps": apps, "desk": c.desk, "pins": c.pins, "cats": cats::ALL})
        };
        self.post(kind, &m);
    }

    pub fn send_all(&self) {
        for k in [DRAWER, SEARCH, DESK, SETTINGS] {
            self.send_apps(k);
        }
        self.last_tasks.borrow_mut().clear();
        self.refresh_tasks();
    }

    pub fn task_icon(&self, id: &str) -> (String, bool) {
        self.tasks.borrow().iter().find(|t| t.id == id).map(|t| (t.icon.clone(), t.full)).unwrap_or_default()
    }

    pub fn refresh_tasks(&self) {
        let wins = sys::windows(&mut self.cache.borrow_mut());
        let mut tasks: Vec<Task> = vec![];
        {
            let apps = self.apps.borrow();
            for p in &self.cfg.borrow().pins {
                if let Some(a) = apps.iter().find(|a| a.id == *p) {
                    tasks.push(Task {
                        id: a.id.clone(),
                        name: a.name.clone(),
                        icon: a.icon.clone(),
                        full: a.full,
                        wins: vec![],
                    });
                }
            }
            for w in wins {
                let explorer = w.exe.to_lowercase().ends_with("\\explorer.exe");
                let hit = apps
                    .iter()
                    .find(|a| !w.aumid.is_empty() && a.id.eq_ignore_ascii_case(&w.aumid))
                    .or_else(|| apps.iter().find(|a| !a.target.is_empty() && a.target.eq_ignore_ascii_case(&w.exe)))
                    .or_else(|| apps.iter().find(|a| explorer && a.id == "Microsoft.Windows.Explorer"));
                let id = hit.map(|a| a.id.clone()).unwrap_or_else(|| w.exe.clone());
                if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
                    t.wins.push(w.hwnd);
                    continue;
                }
                let (name, icon, full) = match hit {
                    Some(a) => (a.name.clone(), a.icon.clone(), a.full),
                    None => {
                        let (i, f) = self
                            .exe_icons
                            .borrow_mut()
                            .entry(w.exe.clone())
                            .or_insert_with(|| apps::exe_icon(&w.exe, &data_dir().join("ui").join("icons")).unwrap_or_default())
                            .clone();
                        let n = std::path::Path::new(&w.exe)
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default();
                        (n, i, f)
                    }
                };
                tasks.push(Task {
                    id,
                    name,
                    icon,
                    full,
                    wins: vec![w.hwnd],
                });
            }
        }
        // icons already on the bar keep their place; new ones go last
        {
            let old = self.tasks.borrow();
            let pins = self.cfg.borrow().pins.clone();
            let n = tasks.iter().take_while(|t| pins.contains(&t.id)).count();
            tasks[n..].sort_by_key(|t| old.iter().position(|o| o.id == t.id).unwrap_or(usize::MAX));
            // then the places chosen by dragging
            let order = &self.cfg.borrow().order;
            tasks.sort_by_key(|t| order.iter().position(|o| *o == t.id).unwrap_or(usize::MAX));
        }
        let fg = unsafe { GetForegroundWindow().0 as isize };
        let every = self.cfg.borrow().prefs.all_screens;
        // the displays an app is visible on
        let mut on: Vec<Vec<usize>> = vec![];
        {
            let (mut seen, mut homes) = (self.seen.borrow_mut(), self.homes.borrow_mut());
            for t in &tasks {
                let mut at = vec![];
                for w in &t.wins {
                    if let Some(r) = unsafe { fly::bounds(HWND(*w as _)) } {
                        seen.insert(*w, r);
                        homes.insert(t.id.clone(), r);
                        at.push(if every { unsafe { self.mon_of(HWND(*w as _)) } } else { 0 });
                    }
                }
                at.sort();
                at.dedup();
                on.push(at);
            }
            seen.retain(|w, _| tasks.iter().any(|t| t.wins.contains(w)));
        }
        let fg_at = if every { unsafe { self.mon_of(HWND(fg as _)) } } else { 0 };
        let items: Vec<Value> = tasks
            .iter()
            .zip(&on)
            .map(|(t, on)| json!({"on": on, "id": t.id, "name": t.name, "icon": t.icon, "full": t.full, "n": t.wins.len(), "active": if t.wins.contains(&fg) { fg_at as i32 } else { -1 }}))
            .collect();
        *self.tasks.borrow_mut() = tasks;
        let s = json!(items).to_string();
        if *self.last_tasks.borrow() != s {
            *self.last_tasks.borrow_mut() = s;
            for i in 0..self.mons.len() {
                self.post(App::bar_view(i), &json!({"t": "tasks", "items": items, "mon": i}));
            }
        }
    }

    /// The settings window is open, but not over the strip the bar takes its colours from.
    pub fn clear_of_bar(&self) -> bool {
        let limit = self.screen().size().1 - self.screen().bar_h;
        self.floating() && self.views.borrow().get(SETTINGS).is_some_and(|v| v.rect.bottom < limit)
    }

    pub unsafe fn tick(&self) {
        if self.dirty.get() {
            self.save();
        }
        let n = self.ticks.get();
        self.ticks.set(n.wrapping_add(1));
        if n == 40 {
            // everything is loaded by now
            let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
        }
        if n % 6 == 0 && !screens().iter().map(|s| s.key).eq(self.mons.iter().map(|m| m.screen.key)) {
            return restart();
        }
        // the status refreshes more often while its panel is open
        if n % 6 == 0 || self.open.get() == QUICK {
            let s = sys::status();
            let t = s.to_string();
            if *self.last_status.borrow() != t {
                *self.last_status.borrow_mut() = t;
                self.post_bars(&json!({"t": "status", "s": s}));
                self.post(QUICK, &json!({"t": "status", "s": s}));
            }
        }
        if n > 0 && n % 1700 == 0 {
            self.scan_apps();
        }
        self.refresh_tasks();
        self.peek_refresh();
        self.update_bars();
    }
}

unsafe fn restart() {
    let _ = std::process::Command::new(std::env::current_exe().unwrap_or_default())
        .args(["--wait", &std::process::id().to_string()])
        .spawn();
    PostQuitMessage(0);
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(a) = app() else { return DefWindowProcW(h, msg, wp, lp) };
    thread_local!(static CREATED: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    if msg == CREATED.with(|c| *c) && h == a.bar {
        restart();
        return LRESULT(0);
    }
    match msg {
        WM_NCHITTEST if h == a.fx => return LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MOUSEWHEEL
        | WM_MOUSEHWHEEL | WM_MOUSELEAVE => {
            a.mouse(h, msg, wp, lp);
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE if h != a.panel => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
            let mut cur = HCURSOR::default();
            if let Some(v) = a.views.borrow().get(a.view_of(h)) {
                let _ = v.comp.Cursor(&mut cur);
            }
            SetCursor(if cur.is_invalid() { LoadCursorW(None, IDC_ARROW).ok() } else { Some(cur) });
            return LRESULT(1);
        }
        WM_SETFOCUS if h == a.panel => a.focus(),
        WM_ACTIVATE if h == a.panel && (wp.0 & 0xffff) == 0 => {
            // a click in another window; our own bar handles its buttons itself
            if !a.is_bar(HWND(lp.0 as _)) && !a.floating() {
                a.close(false);
            }
        }
        WM_TIMER if wp.0 == T_TICK => {
            a.tick();
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == T_PEEK => {
            a.peek_frame();
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == T_WATCH => {
            a.peek_watch();
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == T_HIDE => {
            let _ = KillTimer(Some(a.panel), T_HIDE);
            if a.open.get() == 0 {
                let _ = ShowWindow(a.panel, SW_HIDE);
                a.after_setup();
            }
            return LRESULT(0);
        }
        WM_HOTKEY => {
            a.toggle_here(if wp.0 == 2 { SEARCH } else { DRAWER });
            return LRESULT(0);
        }
        MSG_CMD => {
            match wp.0 {
                DRAWER | SEARCH | QUICK | SETTINGS => a.toggle_here(wp.0),
                _ => PostQuitMessage(0),
            }
            return LRESULT(0);
        }
        MSG_FRAME => {
            a.fly_frame();
            return LRESULT(0);
        }
        MSG_RADIO => {
            let v = radio::STATE.lock().unwrap().take();
            if let Some(v) = v {
                a.post(QUICK, &json!({"t": "radios", "r": v}));
            }
            return LRESULT(0);
        }
        MSG_WEB => {
            let q = std::mem::take(&mut *a.queue.borrow_mut());
            for (k, s) in q {
                a.on_web(k, &s);
            }
            return LRESULT(0);
        }
        MSG_APPS => {
            let got = a.rx.borrow().as_ref().and_then(|r| r.try_recv().ok());
            if let Some((v, done)) = got {
                // partial lists only matter on the first start, while icons are extracted
                if done || v.len() > a.apps.borrow().len() {
                    *a.apps.borrow_mut() = v;
                    if done {
                        log(format!("{} apps", a.apps.borrow().len()));
                        a.seed();
                    }
                    a.send_all();
                }
            }
            return LRESULT(0);
        }
        WM_CLOSE => return LRESULT(0),
        WM_ENDSESSION => sys::show_taskbar(),
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}
