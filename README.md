# claude-sticky-notify

[![Release](https://img.shields.io/github/v/release/librehyangSu/claude-sticky-notify)](https://github.com/librehyangSu/claude-sticky-notify/releases/latest) [![CI](https://img.shields.io/github/actions/workflow/status/librehyangSu/claude-sticky-notify/ci.yml?branch=main&label=CI)](https://github.com/librehyangSu/claude-sticky-notify/actions/workflows/ci.yml) [![Rust](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FlibrehyangSu%2Fclaude-sticky-notify%2Fmain%2FCargo.toml&query=%24.package%5B%27rust-version%27%5D&label=rust&suffix=%2B&color=orange&logo=rust)](Cargo.toml) [![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)](#install) [![License](https://img.shields.io/github/license/librehyangSu/claude-sticky-notify)](LICENSE)

**English** | [한국어](README.ko.md)

**A Claude Code notification that stays on screen until you check it**

![Task complete](docs/screenshot-en.png)
![Waiting for your response](docs/screenshot-ask-en.png)

When Claude Code finishes or needs your answer, a banner appears at the top of the screen.
Unlike OS notifications that fade after a few seconds, it stays until you close it.

| | OS notification | claude-sticky-notify |
|---|---|---|
| How long it shows | A few seconds | **Until you check it** |
| Back from a break | Missed | **Right there** |
| Focus | May steal it | Never steals it |

Each Claude Code session gets its own row, so when several projects finish one after another,
none of them is lost. A row closes when you click it or type in that session again;
right-click clears them all. Drag the banner to move it; later banners open where you left it.

## Install

**Windows**

```powershell
irm https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.ps1 | iex
```

**macOS / Linux**

```sh
curl -fsSL https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.sh | sh
```

**Rust (cargo)** (Rust 1.88 or newer)

```sh
cargo install --git https://github.com/librehyangSu/claude-sticky-notify
claude-sticky-notify install
```

The hooks are added to `~/.claude/settings.json` and take effect in new Claude Code sessions.

**Uninstall**

```powershell
& "$env:USERPROFILE\.claude\bin\claude-sticky-notify.exe" uninstall | Out-Host
```

```sh
~/.claude/bin/claude-sticky-notify uninstall
```

## Settings

```sh
~/.claude/bin/claude-sticky-notify config set language en   # auto (default) | en | ko
~/.claude/bin/claude-sticky-notify config set theme auto     # clay (default) | auto | light | dark
~/.claude/bin/claude-sticky-notify config set rows 1         # 1 to 5 (default 3)
~/.claude/bin/claude-sticky-notify config set opacity 0.8   # 0.3 to 1 (default, opaque)
~/.claude/bin/claude-sticky-notify config reset position    # back to the top center
~/.claude/bin/claude-sticky-notify config                   # show current settings
~/.claude/bin/claude-sticky-notify config reset             # back to defaults
```

- `language`: banner language. `auto` follows the OS display language (`LANG` and friends on macOS and Linux).
- `theme`: banner colors. `clay` is Claude's color; `light` and `dark` are neutral with only the ✻ mark in clay; `auto` follows the OS light/dark mode (on Linux, GNOME's `color-scheme` or `GTK_THEME`). `light` and `dark` keep text at WCAG AA contrast (4.5:1 or more).
- `rows`: how many sessions show as rows; the rest are counted on a "+N" line.
- `opacity`: how see-through the banner is. On Linux it needs a compositing window manager; without one the banner stays opaque.
- `position`: where the banner opens. Dragging the banner sets it; `auto` is the top center of the screen with the mouse pointer.
- Settings live in `~/.claude/claude-sticky-notify.json` and apply from the next banner.

## Notes

- Not a background app: it runs only while a banner is shown, using about 100 KB of memory on Windows.
- To close banners only by clicking, run `~/.claude/bin/claude-sticky-notify install --no-auto-dismiss`.
- The banner is drawn natively on every OS. On Linux it is an X11 window (XWayland on Wayland desktops); without an X server it falls back to desktop notifications. The Linux banner has only been tested on a virtual X server so far, not yet on real GNOME or KDE desktops.
- To install a specific version, set `CLAUDE_STICKY_NOTIFY_VERSION` to a tag (e.g. `v0.1.0`) before the install command.

## Development

```sh
cargo build --release
cargo test
cargo run --release -- install   # install the build you just made
```

## License

MIT · An unofficial community tool, not affiliated with Anthropic.
