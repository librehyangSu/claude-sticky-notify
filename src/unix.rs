//! Shared by the macOS and Linux back ends: language detection, launching the detached
//! banner process, and a per-user Unix socket that keeps a single banner and lets later
//! hooks update or close it.

use crate::items::Msg;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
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

/// The banner socket, in a directory only this user can enter, so another user can neither
/// connect to it nor put their own socket in its place: `$XDG_RUNTIME_DIR` on Linux,
/// `$TMPDIR` on macOS (both private), else a private folder of our own in the shared /tmp.
/// None if that folder exists but is not ours and private (then no single banner).
fn socket_path() -> Option<PathBuf> {
    let uid = unsafe { getuid() };
    let name = format!("claude-sticky-notify-{uid}.sock");
    let xdg = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    if let Some(dir) = xdg.into_iter().chain([std::env::temp_dir()]).find(|d| is_private(d, uid)) {
        return Some(dir.join(name));
    }
    let dir = std::env::temp_dir().join(format!("claude-sticky-notify-{uid}"));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&dir);
    is_private(&dir, uid).then(|| dir.join(name))
}

/// A real directory (not a symlink) owned by `uid` that nobody else can enter.
fn is_private(dir: &Path, uid: u32) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
}

/// Sends a message to the running banner. Returns false if no banner is running.
pub fn send(msg: &Msg) -> bool {
    match socket_path().map(UnixStream::connect) {
        Some(Ok(mut s)) => s.write_all(msg.encode().as_bytes()).is_ok(),
        _ => false,
    }
}

/// Whether this process owns the socket (and so removes it on exit).
static BOUND: AtomicBool = AtomicBool::new(false);

/// Claims the banner socket. Returns None if another banner already owns it.
pub fn bind() -> Option<UnixListener> {
    let path = socket_path()?;
    let listener = UnixListener::bind(&path).ok().or_else(|| {
        if UnixStream::connect(&path).is_ok() {
            return None; // a live banner (it ignores this empty connection)
        }
        // left behind by a banner that did not exit cleanly
        let _ = std::fs::remove_file(&path);
        UnixListener::bind(&path).ok()
    })?;
    BOUND.store(true, Ordering::Relaxed);
    Some(listener)
}

/// Reads one message from an accepted connection.
pub fn read_msg(mut stream: UnixStream) -> Option<Msg> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    Msg::decode(&buf)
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
    if !BOUND.load(Ordering::Relaxed) {
        return;
    }
    if let Some(path) = socket_path() {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_directories_only() {
        use std::os::unix::fs::PermissionsExt;
        let uid = unsafe { getuid() };
        let base = std::env::temp_dir().join(format!("csn-test-{}", std::process::id()));
        let dir = base.join("dir");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).unwrap();
        assert!(is_private(&dir, uid));
        assert!(!is_private(&dir, uid + 1)); // someone else's
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!is_private(&dir, uid)); // others can enter
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link = base.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(!is_private(&link, uid)); // a symlink could be swapped
        assert!(!is_private(&base.join("missing"), uid));
        std::fs::remove_dir_all(&base).unwrap();
    }
}

