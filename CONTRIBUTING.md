# Contributing

Bug reports, ideas and pull requests are welcome.

**Reporting a bug:** include your Windows version, screen resolution and scaling, and
`%LOCALAPPDATA%\BlurDesk\log.txt` (Settings → General → BlurDesk files). Read the log before
posting it, in case it mentions something you would rather keep private.

**Changing the code**

1. Install [Rust](https://rustup.rs) with the MSVC toolchain.
2. `cargo run --release` builds and starts BlurDesk. If it is already running, stop it first with `BlurDesk.exe --quit`.
3. The pages in `ui/` are embedded in the .exe, so UI changes need a rebuild too.
4. Run `cargo test` before opening a pull request.

**Adding a setting:** add the field, its default and its allowed range in `src/prefs.rs`, then a
`row(...)` in `ui/settings.html`. Pages read it from `prefs`.

**Translating:** the UI strings are Romanian, and `ui/i18n.js` maps them to English. The comment at
the top of that file explains how to add a language. The native menus are in `src/panel.rs`.

**App in the wrong folder?** Add a keyword to `RULES` in `src/cats.rs`.
