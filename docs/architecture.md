# Architecture

## Flow

1. `install` copies the binary to `~/.claude/bin` and adds hooks to `~/.claude/settings.json`
   (only its own; other hooks are kept, and `uninstall` removes just these).

   | Hook | Command |
   |---|---|
   | `Stop` | `done` |
   | `Notification` (permission, idle, elicitation) and `PreToolUse` `AskUserQuestion` | `ask` |
   | `UserPromptSubmit` and `PostToolUse` `AskUserQuestion` (unless `--no-auto-dismiss`) | `dismiss` |

2. A hook runs `claude-sticky-notify done|ask|dismiss` with JSON on stdin (`session_id`, `cwd`,
   `transcript_path`, and `prompt` for `UserPromptSubmit`). The item id is the `session_id`;
   the row shows the project name from `cwd` and the session title, read from the end of the
   transcript (`title.rs`; an undocumented format, so a row may show no title).
3. If a banner is already up, the hook process sends it the message and exits. Otherwise it
   starts a detached `--show <payload>` child with no inherited pipes and exits at once.
4. The banner process keeps the items (newest first, `rows` rows and a "+N" line), redraws on
   each message, and exits when the last row closes.

`dismiss` from `UserPromptSubmit` ignores prompts that are not the user's own (messages from
other sessions, coordinator messages, task notifications); see `typed_by_user` in `main.rs`.

## Modules

| File | What |
|---|---|
| `main.rs` | CLI, hook entry point, and the Windows banner (Win32, GDI) |
| `macos.rs` | macOS banner: `NSPanel` through the Objective-C runtime |
| `linux.rs` | Linux banner: override-redirect X11 window, cairo/pango; falls back to `notify-send` / `zenity` |
| `unix.rs` | macOS/Linux shared: locale, detached launch, per-user socket |
| `items.rs` | Items, rows and the message format shared by every platform |
| `place.rs` | Banner placement and drag math (fractions of the work area) |
| `theme.rs` | Color palettes (`clay`, `light`, `dark`) |
| `title.rs` | Session title from the end of the transcript |
| `config.rs` | `config` command and `~/.claude/claude-sticky-notify.json` |
| `install.rs` | `install` / `uninstall` and settings.json editing |
| `json.rs` | Minimal JSON that keeps key order and number formatting |

## One banner at a time

- Windows: the banner window has the class `ClaudeStickyNotify`; hooks find it and send
  `WM_COPYDATA`.
- macOS/Linux: a Unix socket in a private per-user directory (`$XDG_RUNTIME_DIR`, `$TMPDIR`,
  or `/tmp/claude-sticky-notify-<uid>` with mode 0700).

## Settings

`language` (`auto`/`en`/`ko`), `theme` (`clay`/`auto`/`light`/`dark`), `rows` (1–5), `opacity` (0.3–1) and
`position` (`auto` or `x,y` fractions, saved by dragging). The banner falls back to defaults
on any bad value; `config set` is strict.

## CI

`ci.yml`: build and test on three OSes, an MSRV build, and real-banner runs on macOS and on
Xvfb (rows, dismiss, drag, opacity, the no-display fallback). `release.yml`: builds six
binaries on a `v*` tag and attaches them with `SHA256SUMS.txt`.
