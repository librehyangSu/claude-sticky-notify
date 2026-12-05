//! Click to focus: the hook records its ancestor processes (shell → `claude` → terminal or
//! editor), and a click on the item brings the nearest of them that owns a window to the
//! front. This finds the window, not a tab inside it.
//!
//! The lookup happens at click time, so a window opened or closed in the meantime counts.
//! Activation lives here for Windows; macOS and Linux do it in their banner modules, which
//! already talk to AppKit and X.

/// How far up the process tree to look.
const MAX_DEPTH: usize = 24;

/// The parent, grandparent, ... of this process, nearest first.
#[cfg(not(windows))]
pub fn ancestors() -> Vec<u32> {
    let mut out = Vec::new();
    let mut pid = std::os::unix::process::parent_id();
    while pid > 1 && out.len() < MAX_DEPTH && !out.contains(&pid) {
        out.push(pid);
        match parent_of(pid) {
            Some(p) => pid = p,
            None => break,
        }
    }
    out
}

/// Linux: the 4th field of /proc/<pid>/stat (after the command name, which may hold spaces).
#[cfg(target_os = "linux")]
fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

/// macOS: `proc_pidinfo(PROC_PIDTBSDINFO)`; `pbi_ppid` is the 5th u32 of `proc_bsdinfo`.
#[cfg(target_os = "macos")]
fn parent_of(pid: u32) -> Option<u32> {
    unsafe extern "C" {
        fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, buffer: *mut std::ffi::c_void, size: i32) -> i32;
    }
    const PROC_PIDTBSDINFO: i32 = 3;
    let mut info = [0u64; 17]; // sizeof(struct proc_bsdinfo) == 136
    let size = std::mem::size_of_val(&info) as i32;
    let n = unsafe { proc_pidinfo(pid as i32, PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    (n == size).then(|| (info[2] & 0xFFFF_FFFF) as u32) // bytes 16..20, little endian
}

#[cfg(windows)]
pub use win::{activate, ancestors};

#[cfg(windows)]
#[allow(non_snake_case, clippy::upper_case_acronyms)]
mod win {
    use super::MAX_DEPTH;
    use crate::items::Item;
    use std::collections::HashMap;
    use std::ffi::c_void;

    type HWND = *mut c_void;
    type HANDLE = *mut c_void;

    #[repr(C)]
    struct PROCESSENTRY32W {
        dwSize: u32,
        cntUsage: u32,
        th32ProcessID: u32,
        th32DefaultHeapID: usize,
        th32ModuleID: u32,
        cntThreads: u32,
        th32ParentProcessID: u32,
        pcPriClassBase: i32,
        dwFlags: u32,
        szExeFile: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HANDLE;
        fn Process32FirstW(snap: HANDLE, pe: *mut PROCESSENTRY32W) -> i32;
        fn Process32NextW(snap: HANDLE, pe: *mut PROCESSENTRY32W) -> i32;
        fn CloseHandle(h: HANDLE) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn AttachConsole(pid: u32) -> i32;
        fn FreeConsole() -> i32;
        fn GetConsoleWindow() -> HWND;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(f: unsafe extern "system" fn(HWND, isize) -> i32, param: isize) -> i32;
        fn GetWindowThreadProcessId(h: HWND, pid: *mut u32) -> u32;
        fn IsWindowVisible(h: HWND) -> i32;
        fn GetWindow(h: HWND, cmd: u32) -> HWND;
        fn GetAncestor(h: HWND, flags: u32) -> HWND;
        fn GetWindowTextW(h: HWND, buf: *mut u16, n: i32) -> i32;
        fn GetWindowLongW(h: HWND, index: i32) -> i32;
        fn IsIconic(h: HWND) -> i32;
        fn ShowWindow(h: HWND, cmd: i32) -> i32;
        fn SetForegroundWindow(h: HWND) -> i32;
    }

    /// Processes that own windows unrelated to the session: stop before them.
    const STOP_AT: [&str; 5] = ["explorer.exe", "svchost.exe", "services.exe", "wininit.exe", "winlogon.exe"];

    pub fn ancestors() -> Vec<u32> {
        const TH32CS_SNAPPROCESS: u32 = 0x2;
        let mut parents = HashMap::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return Vec::new();
            }
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut pe);
            while ok != 0 {
                let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
                parents.insert(pe.th32ProcessID, (pe.th32ParentProcessID, name));
                ok = Process32NextW(snap, &mut pe);
            }
            CloseHandle(snap);
        }
        let mut out = Vec::new();
        let mut pid = unsafe { GetCurrentProcessId() };
        while let Some((parent, _)) = parents.get(&pid) {
            pid = *parent;
            match parents.get(&pid) {
                Some((_, name)) if pid != 0 && !STOP_AT.contains(&name.as_str()) && !out.contains(&pid) && out.len() < MAX_DEPTH => out.push(pid),
                _ => break,
            }
        }
        out
    }

    /// Brings the window of the item's session to the front. False if none was found.
    pub fn activate(item: &Item) -> bool {
        let found = item.pids.iter().find_map(|&pid| unsafe { console_window(pid).or_else(|| top_window(pid, &item.project)) });
        match found {
            Some(w) => unsafe {
                const SW_RESTORE: i32 = 9;
                if IsIconic(w) != 0 {
                    ShowWindow(w, SW_RESTORE);
                }
                // allowed: the click on the banner was the last input
                SetForegroundWindow(w) != 0
            },
            None => false,
        }
    }

    /// A classic console window, or for a pseudo console (Windows Terminal) the terminal
    /// window that owns it.
    unsafe fn console_window(pid: u32) -> Option<HWND> {
        const GA_ROOTOWNER: u32 = 3;
        unsafe {
            FreeConsole();
            if AttachConsole(pid) == 0 {
                return None;
            }
            let w = GetConsoleWindow();
            FreeConsole();
            if w.is_null() {
                return None;
            }
            if IsWindowVisible(w) != 0 {
                return Some(w);
            }
            let owner = GetAncestor(w, GA_ROOTOWNER);
            (!owner.is_null() && owner != w && IsWindowVisible(owner) != 0).then_some(owner)
        }
    }

    struct Search {
        pid: u32,
        found: Vec<(HWND, String)>,
    }

    /// A visible, titled top-level window of `pid`; with several (VS Code, Windows Terminal),
    /// the one whose title names the project.
    unsafe fn top_window(pid: u32, project: &str) -> Option<HWND> {
        unsafe extern "system" fn each(w: HWND, param: isize) -> i32 {
            const GW_OWNER: u32 = 4;
            const GWL_EXSTYLE: i32 = -20;
            const WS_EX_TOOLWINDOW: i32 = 0x80;
            unsafe {
                let s = &mut *(param as *mut Search);
                let mut owner = 0;
                GetWindowThreadProcessId(w, &mut owner);
                if owner == s.pid && IsWindowVisible(w) != 0 && GetWindow(w, GW_OWNER).is_null() && GetWindowLongW(w, GWL_EXSTYLE) & WS_EX_TOOLWINDOW == 0 {
                    let mut buf = [0u16; 512];
                    let n = GetWindowTextW(w, buf.as_mut_ptr(), buf.len() as i32);
                    if n > 0 {
                        s.found.push((w, String::from_utf16_lossy(&buf[..n as usize])));
                    }
                }
            }
            1
        }
        let mut s = Search { pid, found: Vec::new() };
        unsafe { EnumWindows(each, &raw mut s as isize) };
        let project = project.to_lowercase();
        let named = s.found.iter().find(|(_, t)| !project.is_empty() && t.to_lowercase().contains(&project));
        named.or(s.found.first()).map(|(w, _)| *w)
    }
}
