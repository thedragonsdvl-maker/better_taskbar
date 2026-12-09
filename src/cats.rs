//! Sorts apps into categories (the drawer folders).
use windows::core::*;
use windows::Win32::System::Registry::*;

/// Folder order in the drawer. These names are also the ids stored in config.json.
pub const ALL: [&str; 12] = [
    "Jocuri",
    "Social",
    "Internet",
    "Creativ",
    "Media",
    "Birou",
    "AI",
    "Programare",
    "Dispozitive",
    "Utilitare",
    "Sistem",
    "Altele",
];

/// The same categories, for the English menus.
pub const EN: [&str; 12] = [
    "Games",
    "Social",
    "Internet",
    "Creative",
    "Media",
    "Office",
    "AI",
    "Development",
    "Devices",
    "Utilities",
    "System",
    "Other",
];

/// Rules are checked in order. A leading "=" asks for an exact name match.
const RULES: &[(&str, &[&str])] = &[
    (
        "Programare",
        &[
            "roblox studio",
            "visual studio",
            "android studio",
            "for vs 20",
            "debuggable package",
            "node.js",
            "python",
            "idle (",
            "git bash",
            "git gui",
            "git cmd",
            "github",
            "cursor",
            "jac code",
            "docker",
            "postman",
            "intellij",
            "pycharm",
            "webstorm",
            "notepad++",
            "sublime",
            "virtualbox",
            "vmware",
            "application verifier",
            "app cert kit",
            "software development kit",
            "fontforge",
            "unity hub",
            "unreal",
            "arduino",
            "powershell ise",
            "tizen",
        ],
    ),
    (
        "Creativ",
        &[
            "mine-imator",
            "blender",
            "krita",
            "gimp",
            "inkscape",
            "photoshop",
            "illustrator",
            "premiere",
            "after effects",
            "lightroom",
            "davinci",
            "canva",
            "capcut",
            "clipchamp",
            "paint",
            "figma",
            "fl studio",
            "fl cloud",
            "audacity",
            "ableton",
            "obs studio",
            "live studio",
            "sweet home",
            "cadcraft",
            "artcraft",
            "autocad",
            "sketchup",
            "font maker",
            "streamlabs",
            "shotcut",
            "effect house",
        ],
    ),
    (
        "Jocuri",
        &[
            "minecraft",
            "roblox",
            "lunar client",
            "modrinth",
            "curseforge",
            "playnite",
            "steam.exe",
            "epic games",
            "riot",
            "valorant",
            "league of",
            "fortnite",
            "battle.net",
            "ubisoft",
            "ea app",
            "gog galaxy",
            "xbox",
            "game bar",
            "solitaire",
            "forza",
            "ppsspp",
            "pcsx",
            "rpcs3",
            "dolphin",
            "retroarch",
            "ldplayer",
            "ldmulti",
            "mumu",
            "bluestacks",
            "play games",
            "remote play",
            "lagofast",
            "dualsense",
            "ds4windows",
            "medal",
            "geforce now",
            "luatools",
            "nova launcher",
            "\\games\\",
            "joc",
        ],
    ),
    (
        "Social",
        &[
            "whatsapp",
            "telegram",
            "viber",
            "discord",
            "snapchat",
            "instagram",
            "facebook",
            "messenger",
            "tiktok",
            "zoom",
            "teams",
            "skype",
            "signal",
            "slack",
            "root.exe",
        ],
    ),
    (
        "AI",
        &[
            "chatgpt",
            "claude",
            "gemini",
            "copilot",
            "perplexity",
            "lm studio",
            "ollama",
            "wispr",
            "dubbing ai",
        ],
    ),
    (
        "Dispozitive",
        &[
            "samsung",
            "galaxy",
            "smartthings",
            "samfw",
            "multi control",
            "multicontrol",
            "epson",
            "canon",
            "printer",
            "easy connection",
            "ezviz",
            "camlytics",
            "stream deck",
            "hator",
            "lenovo",
            "nvidia",
            "logitech",
            "razer",
            "phone",
            "spacedesk",
            "hidhide",
            "synapse",
            "tvsu",
            "device manager",
        ],
    ),
    (
        "Media",
        &[
            "spotify",
            "vlc",
            "media player",
            "netflix",
            "jellyfin",
            "plex",
            "films & tv",
            "zunevideo",
            "music",
            "youtube",
            "photos",
            "fotografii",
            "gallery",
            "galerie",
            "camera",
            "cameră",
            "sound recorder",
            "voicemod",
            "kodi",
            "lav audio",
            "lav video",
            "lav splitter",
            "itunes",
        ],
    ),
    (
        "Internet",
        &[
            "chrome.exe",
            "firefox",
            "msedge",
            "opera",
            "brave",
            "vivaldi",
            "torrent",
            "download manager",
            "parsec",
            "stardesk",
            "teamviewer",
            "anydesk",
            "ultraviewer",
            "remote desktop",
            "quick assist",
            "rutview",
            "rutserv",
            "localsend",
            "google drive",
            "onedrive",
            "dropbox",
            "fing",
            "speedtest",
            "ip scanner",
            "zenmap",
            "nmap",
            "vpn",
            "honeygain",
            "stream to earn",
            "news",
            "weather",
            "vremea",
        ],
    ),
    (
        "Birou",
        &[
            "=word",
            "=excel",
            "=access",
            "powerpoint",
            "outlook",
            "onenote",
            "publisher",
            "spreadsheet",
            "office",
            "calendar",
            "notes",
            "sticky",
            "microsoft to do",
            "whiteboard",
            "acrobat",
            "pdf",
            "moldsign",
            "libreoffice",
            "=mail",
            "power automate",
            "notion",
        ],
    ),
    (
        "Sistem",
        &[
            "administrative",
            "\\windows\\system32\\",
            "\\system32\\",
            ".msc",
            "control panel",
            "windows tools",
            "windows security",
            "immersivecontrolpanel",
            "task manager",
            "terminal",
            "powershell",
            "command prompt",
            "registry editor",
            "file explorer",
            "windowsstore",
            "windows back",
            "get help",
            "get started",
            "feedback hub",
            "digital rights",
            "client.cbs",
            "client.coreai",
            "=run",
            "windows fax",
        ],
    ),
    (
        "Utilitare",
        &[
            "7-zip",
            "winrar",
            "everything",
            "wiztree",
            "powertoys",
            "command palette",
            "revo",
            "recuva",
            "recoverx",
            "4ddig",
            "malwarebytes",
            "translucenttb",
            "calculator",
            "clock",
            "ceas",
            "notepad",
            "snipping",
            "file pilot",
            "sd card",
            "voicemacro",
            "ccleaner",
            "rufus",
            "searchtool",
            "device care",
            "rainmeter",
            "lively",
        ],
    ),
];

/// Executables that Windows itself recognises as games.
pub fn known_games() -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("System\\GameConfigStore\\Children"), None, KEY_READ, &mut root).is_err() {
            return out;
        }
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut n = 256;
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let mut b = [0u16; 1024];
            let mut len = 2048;
            if RegGetValueW(
                root,
                PCWSTR(name.as_ptr()),
                w!("MatchedExeFullPath"),
                RRF_RT_REG_SZ,
                None,
                Some(b.as_mut_ptr() as _),
                Some(&mut len),
            )
            .is_ok()
            {
                out.push(String::from_utf16_lossy(&b[..(len as usize / 2).saturating_sub(1)]).to_lowercase());
            }
        }
        let _ = RegCloseKey(root);
    }
    out
}

pub fn of(name: &str, id: &str, target: &str, games: &[String]) -> &'static str {
    let (n, i, t) = (name.trim().to_lowercase(), id.to_lowercase(), target.to_lowercase());
    if i.starts_with("steam://") || i.starts_with("com.epicgames") || t.contains("\\steamapps\\common\\") || t.contains("\\xboxgames\\") {
        return "Jocuri";
    }
    // the app path without the user name
    let path = t
        .split_once("\\users\\")
        .and_then(|(_, r)| r.split_once('\\'))
        .map(|(_, r)| format!("\\{r}"))
        .unwrap_or(t.clone());
    let hay = format!("{n}|{}|{path}", if i.contains('!') { i.as_str() } else { "" });
    for (cat, words) in RULES {
        for w in *words {
            if w.strip_prefix('=').map_or_else(|| hay.contains(w), |e| n == e) {
                return cat;
            }
        }
    }
    if !t.is_empty() && games.contains(&t) {
        return "Jocuri";
    }
    "Altele"
}
