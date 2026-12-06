# Manual test checklist

Run before a release on each OS you can reach. Unit tests (`cargo test`) cover the JSON,
config and hook-editing logic; this list covers what only a real desktop can show.

To keep your real `~/.claude` untouched, use a sandbox config dir:

```sh
export CLAUDE_CONFIG_DIR="$(mktemp -d)"           # PowerShell: $env:CLAUDE_CONFIG_DIR = "$env:TEMP\csn-test"
```

`$BIN` below means `$CLAUDE_CONFIG_DIR/bin/claude-sticky-notify` (`.exe` on Windows).

## 1. Install

- [ ] One-line installer finishes and prints `claude-sticky-notify installed`
      (to test a branch build instead: `cargo run --release -- install`)
- [ ] `settings.json` has 5 hooks (Stop, Notification, PreToolUse, UserPromptSubmit, PostToolUse)
      and any hooks that were there before are unchanged
- [ ] `$BIN --version` prints the expected version

## 2. Banner

- [ ] `echo '{"cwd":"/x/my-app"}' | $BIN done` shows "Task complete · my-app"
- [ ] `echo '{"cwd":"/x/my-app"}' | $BIN ask` shows "Waiting for your response"
- [ ] The command returns at once (`time` well under 1 s): Claude Code waits for hooks
- [ ] The banner stays until clicked; `$BIN dismiss` closes it
- [ ] A second `done` while a banner is up updates it instead of opening another
- [ ] The banner never takes keyboard focus away from the app you are typing in
- [ ] It appears on the screen you are using (Windows: the active window's; macOS: the mouse pointer's)
- [ ] Windows: over a game in borderless full screen, the banner shows on top and the game keeps running
- [ ] Windows: a game in exclusive full screen (the screen flickers on Alt+Tab) is never thrown out of
      full screen by the banner, also when a session finishes meanwhile; after Alt+Tab the banner
      is on top again
- [ ] Windows: another always-on-top window (Task Manager with "Always on top") opened over the
      banner is covered by it again

## 3. Sessions

Hooks pass `session_id`; send it by hand with
`echo '{"session_id":"a","cwd":"/x/app-a"}' | $BIN done`.

- [ ] Sessions `a` then `b`: one banner, two rows, `b` on top
- [ ] In Claude Code, two sessions in one project show their session titles (renamed ones too),
      as `project · title` right after the row's title, with `dismiss` at the right end of each row
- [ ] `ask` for `a` updates `a`'s row in place (no third row)
- [ ] Five sessions: three rows and a "+2" line
- [ ] `config set rows 1`: one row and a "+4" line; `rows 5`: five rows
- [ ] `echo '{"session_id":"b"}' | $BIN dismiss` removes only `b`'s row; the last one closes the banner
- [ ] Clicking a row removes only that row; right-click closes the banner

## 4. Position, opacity and theme

- [ ] Dragging the banner moves it with the pointer; a tiny wobble while clicking still counts as a click
- [ ] The next banner opens where the last one was dropped (`config` shows `position x,y`)
- [ ] A banner dropped half off screen moves back inside the screen
- [ ] With a second monitor: a banner dragged there stays there while new rows arrive
- [ ] `config reset position` → back to the top center
- [ ] `config set theme light` / `dark` / `clay`: the next banner uses those colors; only the ✻ is clay in light and dark
- [ ] `config set theme auto` follows the OS light/dark mode (Windows: app mode; macOS: Appearance; Linux: GNOME `color-scheme` or `GTK_THEME=Adwaita:dark`)
- [ ] `config set opacity 0.5` → the next banner is see-through; `config reset opacity` → opaque
      (Linux: only with a compositor)

## 5. Language

- [ ] `config set language ko` → next banner is Korean; `en` → English; `reset` → follows the OS
- [ ] `auto` follows the OS: Windows display language; `LANG` / `LC_ALL` on Linux;
      on macOS `LANG`, or the system language list when `LANG` is unset
      (`env -u LANG -u LC_ALL $BIN done`)
- [ ] An English banner with a Korean project name renders both scripts correctly
- [ ] A broken `claude-sticky-notify.json` (e.g. `{ broken`) still shows a banner;
      `config set` refuses to overwrite it

## 6. In Claude Code

- [ ] Right after install, in a session that was already open: when Claude finishes, the done banner appears
- [ ] A permission prompt or `AskUserQuestion` shows the ask banner
- [ ] Sending the next prompt closes the banner (unless installed with `--no-auto-dismiss`)
- [ ] A message from another Claude session, or a background task finishing, does not close it
- [ ] Two sessions finish one after the other: both rows stay; answering one leaves the other

## 7. Uninstall

- [ ] `$BIN uninstall` removes our hooks only, the settings file and the binary

## Platform notes

**macOS** (native AppKit banner; CI also runs it in the `macos-banner` job)

- Check both Apple Silicon and Intel builds if you can.
- `curl` downloads are not quarantined, so Gatekeeper should not block the installer's binary.
  A binary downloaded with a browser is: `xattr -d com.apple.quarantine <file>`.
- The banner shows on every Space and over full-screen apps; no Dock icon appears.
- Light and dark mode, Retina and non-Retina screens, and a second monitor.

**Linux** (native X11 banner with cairo/pango, loaded at run time; CI also runs it on Xvfb
in the `linux-banner` job, with and without a compositor, and checks the row count by height)

- Test GNOME and KDE, on X11 and Wayland (the banner uses XWayland there).
- With a compositor the corners are transparent; without one the window is shaped.
- HiDPI: the size follows `Xft.dpi`.
- Without `XDG_RUNTIME_DIR` the banner socket goes in a private `/tmp/claude-sticky-notify-<uid>`
  folder (mode 700). If that folder is not private (`chmod 777` it to try), hooks fall back
  to desktop notifications instead of using it.
- No X server, or no libX11 / cairo / pango: falls back to `notify-send -u critical`, then
  `zenity`. WSLg does not show the banner window, so it is not a useful test target.
