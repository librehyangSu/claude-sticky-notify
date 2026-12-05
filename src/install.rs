//! `install` / `uninstall`: 자기 자신을 ~/.claude/bin 에 복사하고 settings.json 에 훅을 등록/제거.
//! OS와 상관없이 같은 명령으로 설치되도록 바이너리 안에 내장.

use crate::json::Json;
use std::fs;
use std::path::{Path, PathBuf};

const MARKER: &str = "claude-sticky-notify";

fn claude_dir() -> Result<PathBuf, String> {
    // Claude Code와 동일하게 CLAUDE_CONFIG_DIR 을 우선 사용
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(d));
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    home.map(|h| PathBuf::from(h).join(".claude")).ok_or_else(|| "홈 디렉터리를 찾을 수 없습니다".into())
}

fn exe_name() -> &'static str {
    if cfg!(windows) { "claude-sticky-notify.exe" } else { "claude-sticky-notify" }
}

/// 훅 명령 문자열. Windows의 훅 기본 셸은 Git Bash이므로 슬래시 경로를 사용.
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

/// settings.json 에서 이 프로그램의 훅만 제거 (다른 훅은 유지).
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
    let text = fs::read_to_string(path).map_err(|e| format!("{} 읽기 실패: {e}", path.display()))?;
    let cfg = Json::parse(&text).map_err(|e| format!("{} 파싱 실패: {e}\n파일은 수정하지 않았습니다.", path.display()))?;
    if !matches!(cfg, Json::Obj(_)) {
        return Err(format!("{} 의 최상위가 객체가 아닙니다", path.display()));
    }
    let _ = fs::copy(path, path.with_extension("json.claude-sticky-notify.bak"));
    Ok(cfg)
}

fn save_settings(path: &Path, cfg: &Json) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, cfg.pretty()).and_then(|_| fs::rename(&tmp, path)).map_err(|e| format!("{} 저장 실패: {e}", path.display()))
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
        // 떠 있는 오버레이가 기존 exe를 잠그고 있을 수 있음
        crate::platform::dismiss();
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    if fs::copy(&me, target).is_err() {
        // Windows: 실행 중인 exe는 덮어쓸 수 없지만 이름 변경은 가능
        let old = target.with_extension("old");
        let _ = fs::remove_file(&old);
        fs::rename(target, &old).map_err(|e| format!("{} 교체 실패: {e}", target.display()))?;
        fs::copy(&me, target).map_err(|e| format!("{} 복사 실패: {e}", target.display()))?;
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
    fs::create_dir_all(&bin).map_err(|e| format!("{} 생성 실패: {e}", bin.display()))?;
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
    let hooks = cfg.entry("hooks", Json::Obj(Vec::new())).ok_or("settings.json 의 hooks 가 객체가 아닙니다")?;
    for (ev, g) in add {
        match hooks.entry(ev, Json::Arr(Vec::new())) {
            Some(Json::Arr(a)) => a.push(g),
            _ => return Err(format!("settings.json 의 hooks.{ev} 가 배열이 아닙니다")),
        }
    }
    save_settings(&settings, &cfg)?;

    println!("✻ claude-sticky-notify 설치 완료");
    println!("  실행 파일: {}", exe.display());
    println!("  훅 등록:   {}", settings.display());
    println!("  자동 닫기: {}", if auto_dismiss { "켜짐 (새 프롬프트 입력/질문 응답 시)" } else { "꺼짐 (클릭으로만 닫힘)" });
    println!("  새로 시작한 Claude Code 세션부터 적용됩니다.");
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
        let Some(Json::Arr(stop)) = hooks.get("Stop") else { panic!("Stop 훅이 사라짐") };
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

pub fn uninstall() -> Result<(), String> {
    let dir = claude_dir()?;
    let settings = dir.join("settings.json");
    if settings.exists() {
        let mut cfg = load_settings(&settings)?;
        strip(&mut cfg);
        save_settings(&settings, &cfg)?;
        println!("✻ 훅 제거됨: {}", settings.display());
    }
    crate::platform::dismiss();
    let exe = dir.join("bin").join(exe_name());
    let _ = fs::remove_file(exe.with_extension("old"));
    if exe.exists() {
        std::thread::sleep(std::time::Duration::from_millis(300));
        match fs::remove_file(&exe) {
            Ok(()) => println!("  삭제됨: {}", exe.display()),
            // Windows에서 설치된 exe 자신으로 uninstall 하면 실행 중이라 바로 삭제할 수 없음
            // → 이 프로세스가 끝난 뒤 cmd가 지우도록 예약
            #[cfg(windows)]
            Err(_) => {
                use std::os::windows::process::CommandExt;
                let spawned = std::process::Command::new("cmd")
                    .raw_arg(format!("/c ping -n 2 127.0.0.1 >nul & del /f /q \"{}\"", exe.display()))
                    .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                    .spawn();
                match spawned {
                    Ok(_) => println!("  삭제됨: {}", exe.display()),
                    Err(_) => println!("  실행 파일은 직접 삭제하세요: {}", exe.display()),
                }
            }
            #[cfg(not(windows))]
            Err(_) => println!("  실행 파일은 직접 삭제하세요: {}", exe.display()),
        }
    }
    Ok(())
}
