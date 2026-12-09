//! Installed apps (shell:AppsFolder) and their icons.
use serde::Serialize;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Serialize, Debug)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// the icon fills the whole square, so it is clipped directly to the icon shape
    pub full: bool,
    pub cat: String,
    #[serde(skip)]
    pub target: String,
}

pub fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn unwanted(name: &str, id: &str, target: &str) -> bool {
    let n = name.to_lowercase();
    let i = id.to_lowercase();
    let t = target.to_lowercase();
    if i.starts_with("http:") || i.starts_with("https:") {
        return true;
    }
    if i.starts_with("steam://") {
        return false;
    }
    let ext = [".chm", ".txt", ".url", ".html", ".htm", ".pdf", ".rtf", ".hlp", ".md", ".bat", ".cmd", ".mht"];
    if ext.iter().any(|e| t.ends_with(e) || i.ends_with(e)) {
        return true;
    }
    ["uninstall", "dezinstal", "readme", "release notes", "website", "documentation", "user guide"]
        .iter()
        .any(|w| n.contains(w))
        || ["more...", "license", "module docs", "manuals"].iter().any(|w| n.contains(w))
        || n.ends_with(" (2)")
        || n.ends_with(" help")
        || n.ends_with(" manual")
}

/// Reads every app. Called from a separate (STA) thread.
pub fn scan(icons: &Path, progress: impl Fn(Vec<AppInfo>)) -> Result<Vec<AppInfo>> {
    let mut out: Vec<AppInfo> = vec![];
    let mut seen = HashSet::new();
    let games = crate::cats::known_games();
    let mut last = std::time::Instant::now();
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let en: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut it = [None];
            let mut n = 0;
            if en.Next(&mut it, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(item) = it[0].take() else { break };
            let (Ok(name), Ok(id)) = (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) else {
                continue;
            };
            let (name, id) = (take(name), take(id));
            let target = item
                .cast::<IShellItem2>()
                .and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath))
                .map(take)
                .unwrap_or_default();
            if unwanted(&name, &id, &target) || !seen.insert(name.to_lowercase()) {
                continue;
            }
            let (icon, full) = icon_for(&item, &id, icons).unwrap_or_default();
            let cat = crate::cats::of(&name, &id, &target, &games).to_string();
            out.push(AppInfo {
                id,
                name,
                icon,
                full,
                cat,
                target,
            });
            if last.elapsed().as_millis() > 1500 {
                last = std::time::Instant::now();
                let mut part = out.clone();
                part.sort_by_key(|a| a.name.to_lowercase());
                progress(part);
            }
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    Ok(out)
}

/// Icon of an .exe that is not in the app list.
pub fn exe_icon(exe: &str, icons: &Path) -> Option<(String, bool)> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(exe), None).ok()?;
        icon_for(&item, exe, icons)
    }
}

fn icon_for(item: &IShellItem, id: &str, dir: &Path) -> Option<(String, bool)> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    let stem = format!("{:016x}", h.finish());
    for full in [false, true] {
        let f = format!("{stem}{}.png", if full { "f" } else { "" });
        if dir.join(&f).exists() {
            return Some((f, full));
        }
    }
    let (mut px, mut size) = unsafe { pixels(item, 128)? };
    // small legacy icons arrive centred in a frame: use their real size instead
    for n in [48usize, 32] {
        if let Some((small, _)) = unsafe { pixels(item, n) } {
            let m = (size - n) / 2;
            let diff: u64 = (0..n * n)
                .map(|i| {
                    let k = ((i / n + m) * size + i % n + m) * 4;
                    (0..4).map(|c| px[k + c].abs_diff(small[i * 4 + c]) as u64).sum::<u64>()
                })
                .sum();
            if diff / ((n * n * 4) as u64) < 3 && small.chunks(4).any(|p| p[3] > 100) {
                px = small;
                size = n;
                break;
            }
        }
    }
    // trim empty margins so all icons look equally large
    let (mut x0, mut y0, mut x1, mut y1) = (size, size, 0, 0);
    for y in 0..size {
        for x in 0..size {
            if px[(y * size + x) * 4 + 3] > 24 {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (w, hgt) = (x1 - x0 + 1, y1 - y0 + 1);
    let side = w.max(hgt);
    let (ox, oy) = ((side - w) / 2, (side - hgt) / 2);
    let mut out = vec![0u8; side * side * 4];
    let mut opaque = 0usize;
    for y in 0..hgt {
        for x in 0..w {
            let s = ((y + y0) * size + x + x0) * 4;
            let d = ((y + oy) * side + x + ox) * 4;
            let a = px[s + 3] as u32;
            if a > 0 {
                for k in 0..3 {
                    px[s + k] = ((px[s + k] as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
            if a > 240 {
                opaque += 1;
            }
            out[d] = px[s + 2];
            out[d + 1] = px[s + 1];
            out[d + 2] = px[s];
            out[d + 3] = a as u8;
        }
    }
    let full = side > 60 && opaque as f32 / (side * side) as f32 > 0.93;
    let f = format!("{stem}{}.png", if full { "f" } else { "" });
    let path: PathBuf = dir.join(&f);
    let file = std::fs::File::create(path).ok()?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), side as u32, side as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().ok()?.write_image_data(&out).ok()?;
    Some((f, full))
}

unsafe fn pixels(item: &IShellItem, n: usize) -> Option<(Vec<u8>, usize)> {
    let f: IShellItemImageFactory = item.cast().ok()?;
    let bmp = f.GetImage(SIZE { cx: n as i32, cy: n as i32 }, SIIGBF_ICONONLY).ok()?;
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = n as i32;
    bi.bmiHeader.biHeight = -(n as i32);
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut px = vec![0u8; n * n * 4];
    let dc = GetDC(None);
    let r = GetDIBits(dc, bmp, 0, n as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    let _ = DeleteObject(bmp.into());
    if r == 0 {
        return None;
    }
    // old icons without an alpha channel
    if px.chunks(4).all(|p| p[3] == 0) {
        px.chunks_mut(4).for_each(|p| p[3] = 255);
    }
    Some((px, n))
}
