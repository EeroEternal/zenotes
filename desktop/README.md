# ZeNotes Desktop (Omarchy Arch / Rust + GPUI)

Native GPU-accelerated desktop client for [ZeNotes](https://zenotes.site), built in Rust with **GPUI** (`gpui.rs`, Zed's UI framework) and **GPUI Component**, tailored for **Omarchy Arch Linux** (Wayland / Hyprland).

## Features

- **GPU-Accelerated Native UI**: Built on `gpui 0.3` + `gpui-component 1.1` (Vulkan/wgpu + native Wayland, zero Electron/WebView overhead).
- **Live Omarchy Theme Following**: Reads `~/.local/state/omarchy/current/theme/colors.toml`, detects `light.mode` vs dark themes, follows Hyprland's `decoration:rounding`, and live-reloads when you switch Omarchy themes.
- **3-Pane Zed-Inspired Workspace**:
  - Collapsible left sidebar with smart views (`All Notes`, `Pinned`, `With Media`), color filters, and tag counts.
  - Instant search (`Ctrl+K` / `Ctrl+F`) with color-tinted note cards.
  - Markdown editor with **Edit / Preview** toggle (`Ctrl+P`), **Focus Mode** (`Ctrl+\`), virtualized 120 FPS note list, live Markdown rendering with inline `zenotes:media:` images, and debounced auto-save.
- **Full ZeNotes API Integration**:
  - Sign in / Register against `https://api.zenotes.site/api` (editable server URL).
  - Offline-first local cache (`~/.local/share/zenotes/notes_cache.json`) and media cache (`~/.cache/zenotes/media/`).
  - Attach images via Linux XDG Desktop Portal (`org.freedesktop.portal.FileChooser`).
  - AI OCR & Summary (`/api/notes/:id/analyze`) and one-click public Share links copied to clipboard.

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl + N` | New note |
| `Ctrl + S` | Save note immediately |
| `Ctrl + K` / `Ctrl + F` | Focus search bar |
| `Ctrl + P` | Toggle Edit / Preview |
| `Ctrl + \` | Toggle Focus Mode |
| `Ctrl + R` | Sync with ZeNotes server |
| `Ctrl + B` | Toggle left sidebar |
| `Ctrl + Shift + P` | Pin / unpin current note |
| `Alt + Up` / `Alt + Down` | Select previous / next note |
| `Ctrl + /` or `F1` | Toggle keyboard shortcuts overlay |
| `Ctrl + Q` | Quit ZeNotes |

## Build & Test

```bash
cd desktop
./bin/test
./bin/build
./target/release/zenotes
```

## Install on Omarchy Arch Linux

Install as an Arch package (adds `/usr/bin/zenotes`, icon, and desktop launcher entry for `Super + Space`):

```bash
cd desktop
./bin/install
```

Or install locally for your user without `sudo`:

```bash
cd desktop
./bin/build
install -Dm755 target/release/zenotes ~/.local/bin/zenotes
install -Dm644 pkgbuild/zenotes.svg ~/.local/share/icons/hicolor/scalable/apps/zenotes.svg
install -Dm644 pkgbuild/zenotes.desktop ~/.local/share/applications/zenotes.desktop
```
