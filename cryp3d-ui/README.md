# Cryp3d

Semi-transparent black desktop UI written in **Rust + Tauri v2**.

- Rounded corners, no OS window frame
- Custom **minimize** and **close** buttons
- **Close sends the app to the system tray** (left-click the tray icon to restore, right-click for Show / Quit)
- 5 tabs: **Combat · Players · World · Visuals · Config**, each with a two-column layout of feature cards
- UI only: every switch, slider, selector and button changes local visual state (saved in `localStorage`); nothing connects to games or other processes
- The active tab gets a white fade (strong at the top, fading down)

## Requirements

- [Rust](https://rustup.rs) (stable)
- **Windows:** WebView2 (already included in Windows 10/11) and the "Desktop development with C++" build tools
- **Linux:** `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `build-essential`
- **macOS:** Xcode command line tools

## Run

```bash
cd src-tauri
cargo run
```

## Build an installer / release exe

```bash
cargo install tauri-cli --version "^2"
cd src-tauri
cargo tauri build
```

The release binary ends up in `src-tauri/target/release/` and installers in `src-tauri/target/release/bundle/`.

## Project layout

```
ui/                    HTML / CSS / JS (the interface)
  index.html           title bar, 5 tabs, 5 panels (filled by ui.js)
  style.css            colors, transparency, rounded corners, tab fade
  app.js               tab switching, minimize / close buttons, GitHub updater
  ui.js                reusable components + tab content (toggles, sliders, cards, previews)
src-tauri/
  src/main.rs          Rust: window commands, system tray, close-to-tray
  tauri.conf.json      transparent, frameless window config
  capabilities/        window permissions (dragging)
  icons/               app + tray icons
```

## Tweaks

- Transparency: `--bg` in `ui/style.css` (`rgba(0, 0, 0, 0.72)` — lower the last number for more see-through)
- Corner radius: `--radius` in `ui/style.css`
- Window size: `width` / `height` in `src-tauri/tauri.conf.json`
- Tab content: edit the templates in `ui/ui.js` (`combat`, `players`, `world`, `visuals`, `config`)

## Automatic GitHub Releases (Windows)

The workflow at `.github/workflows/release.yml` builds a Windows x64 NSIS installer and publishes it as a GitHub Release asset whenever a version tag beginning with `v` is pushed.

For the current project version (`0.1.0`), create and push the matching tag from the repository root:

```bash
git tag v0.1.0
git push origin v0.1.0
```

GitHub Actions will compile the app and create the release automatically. The downloadable installer is an `.exe` in the release's Assets section. You do not need to create the GitHub Release manually.

Before publishing another version, update the `version` field in `src-tauri/tauri.conf.json` and the `version` field in `src-tauri/Cargo.toml` to the same value, commit the changes, then push a matching tag (for example, `v0.1.1`).

In the GitHub repository, make sure Actions are enabled and the workflow's `GITHUB_TOKEN` has permission to write contents/releases. The workflow requests `contents: write` itself; the repository's Actions workflow permissions must not block that permission.
