//! Linux, for now: the desktop's notifications (`notify-send -u critical`), falling back to a
//! `zenity` dialog. A native banner is planned (#10).

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub use crate::unix::{attach_console, os_prefers_korean};

fn spawn(mut c: Command) -> bool {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().is_ok()
}

pub fn show(title: &str, sub: &str) {
    // Critical notifications stay until dismissed on most desktops. notify-send exits right
    // after sending, so check its status: without a notification daemon (WSLg, some window
    // managers) it fails, and a zenity dialog is used instead.
    let sent = Command::new("notify-send")
        .args(["-u", "critical", "-a", "Claude Code", title, sub])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !sent {
        let mut z = Command::new("zenity");
        z.args(["--info", "--title=Claude Code", &format!("--text={title}\n{sub}")]);
        spawn(z);
    }
}

pub fn dismiss() {}

pub fn run_overlay(payload: &str) {
    let (t, s) = payload.split_once('\n').unwrap_or((payload, ""));
    show(t, s);
}
