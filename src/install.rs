//! `install` / `uninstall`: copies this binary to ~/.claude/bin and adds or removes its hooks in
//! settings.json. Built into the binary so every OS installs the same way.

use crate::json::Json;
use std::fs;
use std::path::{Path, PathBuf};

const MARKER: &str = "claude-sticky-notify";

pub(crate) fn claude_dir() -> Result<PathBuf, String> {
    // CLAUDE_CONFIG_DIR first, as Claude Code does
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(d));
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    home.map(|h| PathBuf::from(h).join(".claude")).ok_or_else(|| "could not find the home directory".into())
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "claude-sticky-notify.exe" } else { "claude-sticky-notify" }
}

/// The hook command. Hooks run in Git Bash on Windows, so the path uses forward slashes.
fn hook_cmd(exe: &Path, arg: &str) -> String {
    let mut p = exe.to_string_lossy().into_owned();
    if cfg!(windows) {
        p = p.replace('\\', "/");
    }
    if p.contains(' ') { format!("\"{p}\" {arg}") } else { format!("{p} {arg}") }
}

fn group(cmd: String, matcher: Option<&str>) -> Json {
    let mut g = Vec::new();
    if let Some(m) = matcher {
        g.push(("matcher", Json::str(m)));
    }
    let hook = Json::obj(vec![("type", Json::str("command")), ("command", Json::Str(cmd)), ("timeout", Json::Num("10".into()))]);
    g.push(("hooks", Json::Arr(vec![hook])));
    Json::obj(g)
}

fn is_ours(group: &Json) -> bool {
    match group.get("hooks") {
        Some(Json::Arr(hs)) => hs.iter().any(|h| h.get("command").and_then(Json::as_str).is_some_and(|c| c.contains(MARKER))),
        _ => false,
    }
}

/// Removes only this program's hooks from settings.json (other hooks stay).
fn strip(cfg: &mut Json) {
    let Some(Json::Obj(events)) = cfg.get_mut("hooks") else { return };
    for (_, groups) in events.iter_mut() {
        if let Json::Arr(gs) = groups {
            gs.retain(|g| !is_ours(g));
        }
    }
    events.retain(|(_, g)| !matches!(g, Json::Arr(a) if a.is_empty()));
    if events.is_empty() {
        cfg.remove("hooks");
    }
}

fn load_settings(path: &Path) -> Result<Json, String> {
    if !path.exists() {
        return Ok(Json::Obj(Vec::new()));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let cfg = Json::parse(&text).map_err(|e| format!("failed to parse {}: {e}\nThe file was not modified.", path.display()))?;
    if !matches!(cfg, Json::Obj(_)) {
        return Err(format!("{} is not a JSON object", path.display()));
    }
    let _ = fs::copy(path, path.with_extension("json.claude-sticky-notify.bak"));
    Ok(cfg)
}

pub(crate) fn save_json(path: &Path, cfg: &Json) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, cfg.pretty()).and_then(|_| fs::rename(&tmp, path)).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

fn copy_self(target: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if same_file(&me, target) {
        return Ok(());
    }
    if target.exists() {
        // a running banner may hold the old exe open
        crate::platform::dismiss(None);
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    if fs::copy(&me, target).is_err() {
        // Windows: a running exe can't be overwritten, but it can be renamed
        let old = target.with_extension("old");
        let _ = fs::remove_file(&old);
        fs::rename(target, &old).map_err(|e| format!("failed to replace {}: {e}", target.display()))?;
        fs::copy(&me, target).map_err(|e| format!("failed to copy to {}: {e}", target.display()))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(target, fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

pub fn install(auto_dismiss: bool) -> Result<(), String> {
    let dir = claude_dir()?;
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).map_err(|e| format!("failed to create {}: {e}", bin.display()))?;
    let exe = bin.join(exe_name());
    copy_self(&exe)?;

    let settings = dir.join("settings.json");
    let mut cfg = load_settings(&settings)?;
    strip(&mut cfg);

    let mut add = vec![
        ("Stop", group(hook_cmd(&exe, "done"), None)),
        ("Notification", group(hook_cmd(&exe, "ask"), Some("permission_prompt|idle_prompt|elicitation_dialog"))),
        ("PreToolUse", group(hook_cmd(&exe, "ask"), Some("AskUserQuestion"))),
    ];
    if auto_dismiss {
        add.push(("UserPromptSubmit", group(hook_cmd(&exe, "dismiss"), None)));
        add.push(("PostToolUse", group(hook_cmd(&exe, "dismiss"), Some("AskUserQuestion"))));
    }
    let hooks = cfg.entry("hooks", Json::Obj(Vec::new())).ok_or("\"hooks\" in settings.json is not an object")?;
    for (ev, g) in add {
        match hooks.entry(ev, Json::Arr(Vec::new())) {
            Some(Json::Arr(a)) => a.push(g),
            _ => return Err(format!("\"hooks.{ev}\" in settings.json is not an array")),
        }
    }
    save_json(&settings, &cfg)?;

    println!("claude-sticky-notify installed");
    println!("  binary:      {}", exe.display());
    println!("  hooks added: {}", settings.display());
    println!("  auto-close:  {}", if auto_dismiss { "on (when you send a prompt or answer a question)" } else { "off (click to close)" });
    println!("  Takes effect in new Claude Code sessions.");
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let dir = claude_dir()?;
    let settings = dir.join("settings.json");
    if settings.exists() {
        let mut cfg = load_settings(&settings)?;
        strip(&mut cfg);
        save_json(&settings, &cfg)?;
        println!("claude-sticky-notify hooks removed: {}", settings.display());
    }
    let config = crate::config::path()?;
    if config.exists() {
        crate::config::remove(&config)?;
        println!("  deleted: {}", config.display());
    }
    crate::platform::dismiss(None);
    let exe = dir.join("bin").join(exe_name());
    let _ = fs::remove_file(exe.with_extension("old"));
    if exe.exists() {
        std::thread::sleep(std::time::Duration::from_millis(300));
        match fs::remove_file(&exe) {
            Ok(()) => println!("  deleted: {}", exe.display()),
            // On Windows the installed exe can't delete itself while it runs:
            // have cmd delete it after this process exits
            #[cfg(windows)]
            Err(_) => {
                use std::os::windows::process::CommandExt;
                let spawned = std::process::Command::new("cmd")
                    .raw_arg(format!("/c ping -n 2 127.0.0.1 >nul & del /f /q \"{}\"", exe.display()))
                    .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                    .spawn();
                match spawned {
                    Ok(_) => println!("  deleted: {}", exe.display()),
                    Err(_) => println!("  please delete it manually: {}", exe.display()),
                }
            }
            #[cfg(not(windows))]
            Err(_) => println!("  please delete it manually: {}", exe.display()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_removes_only_our_hooks() {
        let src = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo hi"}]},{"hooks":[{"type":"command","command":"/x/claude-sticky-notify done"}]}],"UserPromptSubmit":[{"hooks":[{"type":"command","command":"/x/claude-sticky-notify dismiss"}]}]},"model":"opus"}"#;
        let mut cfg = Json::parse(src).unwrap();
        strip(&mut cfg);
        let hooks = cfg.get("hooks").unwrap();
        assert!(hooks.get("UserPromptSubmit").is_none());
        let Some(Json::Arr(stop)) = hooks.get("Stop") else { panic!("Stop hook was removed") };
        assert_eq!(stop.len(), 1);
        assert!(!is_ours(&stop[0]));
        assert_eq!(cfg.get("model").and_then(Json::as_str), Some("opus"));
    }

    #[test]
    fn strip_drops_empty_hooks_object() {
        let mut cfg = Json::parse(r#"{"hooks":{"Stop":[{"hooks":[{"command":"claude-sticky-notify done"}]}]}}"#).unwrap();
        strip(&mut cfg);
        assert_eq!(cfg, Json::Obj(vec![]));
    }

    #[test]
    fn hook_cmd_quotes_spaces() {
        assert!(hook_cmd(Path::new("/a b/claude-sticky-notify"), "done").starts_with('"'));
        assert!(!hook_cmd(Path::new("/ab/claude-sticky-notify"), "done").starts_with('"'));
    }
}
