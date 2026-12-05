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
- [ ] The banner stays until clicked; `$BIN dismiss` closes it (Windows)
- [ ] A second `done` while a banner is up updates it instead of opening another (Windows)
- [ ] The banner never takes keyboard focus away from the app you are typing in

## 3. Language

- [ ] `config set language ko` → next banner is Korean; `en` → English; `reset` → follows the OS
- [ ] `auto` follows the OS: Windows display language; `LANG` / `LC_ALL` on Linux;
      on macOS `LANG`, or the system language list when `LANG` is unset
      (`env -u LANG -u LC_ALL $BIN done`)
- [ ] An English banner with a Korean project name renders both scripts correctly
- [ ] A broken `claude-sticky-notify.json` (e.g. `{ broken`) still shows a banner;
      `config set` refuses to overwrite it

## 4. In Claude Code

- [ ] Start a new session; when Claude finishes, the done banner appears
- [ ] A permission prompt or `AskUserQuestion` shows the ask banner
- [ ] Sending the next prompt closes the banner (auto-close on)

## 5. Uninstall

- [ ] `$BIN uninstall` removes our hooks only, the settings file and the binary

## Platform notes

**macOS** (currently a stand-in: `osascript` `display alert`)

- Check both Apple Silicon and Intel builds if you can.
- `curl` downloads are not quarantined, so Gatekeeper should not block the installer's binary.
  A binary downloaded with a browser is: `xattr -d com.apple.quarantine <file>`.
- Known limits: one alert per notification (no single banner that updates), `dismiss` does nothing,
  and the alert may open behind the active window.

**Linux** (currently a stand-in: `notify-send -u critical`, falling back to `zenity --info`)

- Test GNOME and KDE, on X11 and Wayland.
- Without a notification daemon (minimal window managers, WSLg) `notify-send` fails and
  `zenity` is used; with neither installed nothing is shown.
- Critical notifications stay until dismissed on GNOME and KDE; other daemons may time them out.
