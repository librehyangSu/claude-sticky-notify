# claude-sticky-notify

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
none of them is lost. Click a row to jump to that session's terminal or editor window
(it comes to the front and the row closes); a row also closes when you type in that
session again. Right-click clears them all.

## Install

**Windows**

```powershell
irm https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.ps1 | iex
```

**macOS / Linux**

```sh
curl -fsSL https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.sh | sh
```

**Rust (cargo)**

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
~/.claude/bin/claude-sticky-notify config                   # show current settings
~/.claude/bin/claude-sticky-notify config reset             # back to defaults
```

- `language`: banner language. `auto` follows the OS display language (`LANG` and friends on macOS and Linux).
- Settings live in `~/.claude/claude-sticky-notify.json` and apply from the next banner.

## Notes

- Not a background app: it runs only while a banner is shown, using about 100 KB of memory on Windows.
- To close banners only by clicking, run `~/.claude/bin/claude-sticky-notify install --no-auto-dismiss`.
- Clicking a row brings the window that runs the session to the front (the terminal or editor), not a specific tab. Sessions in the Claude desktop app bring the app forward. On Linux, windows of native Wayland apps cannot be focused this way.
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
