# BlurDesk

A glass taskbar, app drawer and search for Windows, with real blur and fluid motion, inspired by
Samsung DeX / One UI. Written in Rust; one small .exe, nothing to install.

![Settings](docs/settings.png)

*[Română](README.ro.md)*

## Features

- **Bar** on every display, with pinned and running apps, battery, Wi-Fi, volume and clock
- **Genie animation**: windows are pulled into their icon and come back out of it
- **App drawer** that grows out of its button, with apps sorted into folders (games, social, office…)
- **Window previews**: hover an icon to see all its windows live, switch to one or close it
- **Search** for apps, Windows settings, files and the web
- **Quick settings**: volume, brightness, Wi-Fi, Bluetooth
- **Customization**: themes, colors, blur strength, icon shape, layout, animation speed, shortcuts
- English and Romanian

## Install

Requires Windows 11 and the [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/),
which Windows 11 already includes.

Download `BlurDesk.exe` from the Releases page, or build it yourself, and run it. The .exe is not
signed, so Windows SmartScreen may warn you the first time.

| | |
|---|---|
| `Ctrl+Alt+D` | app drawer |
| `Ctrl+Alt+F` | search |
| Drag an icon on the bar | move it |
| Right click on a running app | close it or end its task |
| Right click on the bar | customize, start with Windows, exit |
| Scroll over the volume icon | change the volume |

## Uninstall

Turn off *Start with Windows*, choose *Exit* from the bar's right-click menu, then delete
`BlurDesk.exe` and the folder `%LOCALAPPDATA%\BlurDesk`.

The Windows taskbar is never modified, only made invisible while BlurDesk runs. If BlurDesk is
killed, a small guard process brings the taskbar back.

## Build

```
cargo build --release
```

Needs [Rust](https://rustup.rs) with the MSVC toolchain. The result is `target/release/blurdesk.exe`.

| | |
|---|---|
| `src/main.rs` | startup, windows, message loop, task list |
| `src/panel.rs` | opening and closing panels, animations, menus, input |
| `src/screens.rs` | displays: one bar each, moving the panels |
| `src/fly.rs` | windows flying out of their icon and back |
| `src/peek.rs` | window previews |
| `src/prefs.rs` | settings |
| `src/blur.rs` | screen capture and blur |
| `src/view.rs` | a WebView2 page on a Windows.UI.Composition glass pane |
| `src/apps.rs`, `src/cats.rs` | installed apps, icons, categories |
| `src/sys.rs`, `src/radio.rs` | taskbar, windows, volume, brightness, radios |
| `ui/` | the pages: plain HTML, CSS and JavaScript |

## Known limits

- The desktop row, the notification center and the hidden icons are on the primary display only.
- On other displays, turn on *Show my taskbar on all displays* in Windows, so maximized windows leave room for the bar.
- The blur behind an open panel is a snapshot, so a video behind it looks frozen until it closes.
- Memory use is several hundred MB, most of it WebView2.

## Privacy

BlurDesk has no telemetry or accounts and makes no network requests of its own. A web search opens in your
browser. Settings stay in `%LOCALAPPDATA%\BlurDesk`. The screen pictures used for blur and animations
stay in memory and are never saved.

## License

[MIT](LICENSE). BlurDesk is not affiliated with Samsung or Microsoft.
