//! Shared by the macOS and Linux back ends: language detection, launching the detached
//! banner process, and a per-user Unix socket that keeps a single banner and lets later
//! hooks update or close it.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

unsafe extern "C" {
    fn getuid() -> u32;
    fn setsid() -> i32;
}

pub fn attach_console() {}

/// Locale environment first (what Claude Code passes to hooks). On macOS, apps started
/// from Finder often have no LANG, so fall back to the system language list.
pub fn os_prefers_korean() -> bool {
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            let v = v.to_string_lossy();
            // LANGUAGE is a list like "ko:en"; C/POSIX mean "no preference"
            if !matches!(v.as_ref(), "C" | "POSIX") && !v.starts_with("C.") {
                return crate::is_korean_locale(&v);
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(out) = Command::new("defaults").args(["read", "-g", "AppleLanguages"]).stderr(Stdio::null()).output() {
        // "(\n    \"ko-KR\",\n    \"en-US\"\n)" -> first entry
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(first) = text.trim_start_matches(|c: char| c == '(' || c.is_whitespace()).split([',', '\n']).next() {
            return crate::is_korean_locale(first);
        }
    }
    false
}

/// Starts `<self> --show <payload>` in its own session with no inherited pipes, so the hook
/// returns at once (Claude Code waits for the hook's output to close).
pub fn spawn_detached(payload: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = Command::new(exe);
    c.arg("--show").arg(payload).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        c.pre_exec(|| {
            setsid();
            Ok(())
        });
    }
    let _ = c.spawn();
}

/// Per-user socket path. `$TMPDIR` is per user on macOS; on Linux prefer the private
/// `$XDG_RUNTIME_DIR` and add the uid in case it falls back to the shared /tmp.
fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join(format!("claude-sticky-notify-{}.sock", unsafe { getuid() }))
}

pub enum Msg {
    Show(String),
    Dismiss,
}

fn encode(msg: &Msg) -> String {
    match msg {
        Msg::Show(p) => format!("S{p}"),
        Msg::Dismiss => "D".into(),
    }
}

fn decode(s: &str) -> Option<Msg> {
    match s.split_at_checked(1)? {
        ("S", p) => Some(Msg::Show(p.to_string())),
        ("D", _) => Some(Msg::Dismiss),
        _ => None,
    }
}

/// Sends a message to the running banner. Returns false if no banner is running.
pub fn send(msg: &Msg) -> bool {
    match UnixStream::connect(socket_path()) {
        Ok(mut s) => s.write_all(encode(msg).as_bytes()).is_ok(),
        Err(_) => false,
    }
}

/// Claims the banner socket. Returns None if another banner already owns it.
pub fn bind() -> Option<UnixListener> {
    let path = socket_path();
    if let Ok(l) = UnixListener::bind(&path) {
        return Some(l);
    }
    if UnixStream::connect(&path).is_ok() {
        return None; // a live banner (it ignores this empty connection)
    }
    // left behind by a banner that did not exit cleanly
    let _ = std::fs::remove_file(&path);
    UnixListener::bind(&path).ok()
}

/// Reads one message from an accepted connection.
pub fn read_msg(mut stream: UnixStream) -> Option<Msg> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    decode(&buf)
}

/// Makes this process the running banner: messages are passed to `on_msg` on a background
/// thread. Returns false if another banner already owns the socket.
#[cfg(target_os = "macos")]
pub fn listen(on_msg: fn(Msg)) -> bool {
    let Some(listener) = bind() else { return false };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if let Some(msg) = read_msg(stream) {
                on_msg(msg);
            }
        }
    });
    true
}

/// Removes the socket before the banner exits.
pub fn cleanup() {
    let _ = std::fs::remove_file(socket_path());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_roundtrip() {
        assert!(matches!(decode(&encode(&Msg::Show("a\nb".into()))), Some(Msg::Show(p)) if p == "a\nb"));
        assert!(matches!(decode(&encode(&Msg::Dismiss)), Some(Msg::Dismiss)));
        assert!(decode("").is_none());
        assert!(decode("X").is_none());
    }
}
