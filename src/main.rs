//! claude-sticky-notify
//!
//! A Claude Code notification that stays on screen until you check it.
//! Run from Claude Code hooks (Stop / Notification / PreToolUse), it shows a banner (top center
//! unless dragged elsewhere) until it is clicked or the session gets a new prompt.
//!
//!   claude-sticky-notify install     copy itself to ~/.claude/bin and register the hooks
//!   claude-sticky-notify uninstall   remove the hooks, settings and binary
//!   claude-sticky-notify config      show or change settings (see config.rs)
//!   claude-sticky-notify done | ask  show the banner
//!   claude-sticky-notify dismiss     close the banner
//!
//! Not resident: the hook process exits right away and a detached child process shows the
//! window, exiting when it is closed. If a banner is already up, the notification is added to
//! it: one row per Claude Code session, so one session finishing never hides another.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod install;
mod items;
mod json;
mod place;
mod theme;
mod title;

use std::io::{IsTerminal, Read};
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Banner texts in one language.
struct Texts {
    done: &'static str,
    ask: &'static str,
    hint: &'static str,
}

const EN: Texts = Texts { done: "Task complete", ask: "Waiting for your response", hint: "dismiss" };
const KO: Texts = Texts { done: "작업이 종료됐습니다", ask: "질문에 응답해주세요", hint: "닫기" };

/// `language` setting first, then the OS language.
fn texts() -> &'static Texts {
    match config::get("language").as_str() {
        "ko" => &KO,
        "en" => &EN,
        _ if platform::os_prefers_korean() => &KO,
        _ => &EN,
    }
}

/// Locale names such as `ko_KR.UTF-8`, `ko-KR` or `ko`.
#[cfg_attr(windows, allow(dead_code))]
fn is_korean_locale(s: &str) -> bool {
    let s = s.trim().trim_matches('"').to_ascii_lowercase();
    s == "ko" || s.starts_with("ko_") || s.starts_with("ko-") || s.starts_with("ko.") || s.starts_with("ko:")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(String::as_str).unwrap_or("");

    // internal: the detached child process that shows the window
    if first == "--show" {
        let payload = args.get(1).cloned().unwrap_or_default();
        platform::run_overlay(&payload);
        return;
    }

    // commands run by hand in a terminal
    if matches!(first, "install" | "uninstall" | "config" | "-h" | "--help" | "help" | "-V" | "--version") {
        platform::attach_console();
        let result = match first {
            "install" => install::install(!args.iter().any(|a| a == "--no-auto-dismiss")),
            "uninstall" => install::uninstall(),
            "config" => config::cli(&args[1..]),
            "-V" | "--version" => {
                println!("claude-sticky-notify {VERSION}");
                Ok(())
            }
            _ => {
                print_help();
                Ok(())
            }
        };
        if let Err(e) = result {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }

    let mut mode = "done";
    let mut custom: Option<String> = None;
    let mut with_project = true;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "done" | "stop" => mode = "done",
            "ask" | "question" | "notify" => mode = "ask",
            "dismiss" | "close" => mode = "dismiss",
            "--text" => custom = it.next().cloned(),
            "--no-project" => with_project = false,
            _ => {}
        }
    }

    // Hooks pass JSON on stdin; each Claude Code session gets its own item in the banner.
    let hook = read_stdin_json().and_then(|s| json::Json::parse(&s).ok());
    let field = |k: &str| hook.as_ref().and_then(|j| j.get(k)).and_then(json::Json::as_str).filter(|s| !s.is_empty());
    let cwd = field("cwd");
    let id = field("session_id").or(cwd).unwrap_or_default().to_string();

    if mode == "dismiss" {
        // a message from another session or a finished background task also starts a turn:
        // only the user's own prompts close the banner
        if field("prompt").is_some_and(|p| !typed_by_user(p)) {
            return;
        }
        // from a hook: only that session's item; by hand: everything
        platform::dismiss(hook.is_some().then_some(id));
        return;
    }

    let t = texts();
    let title = custom.unwrap_or_else(|| (if mode == "ask" { t.ask } else { t.done }).to_string());
    let project = if with_project { cwd.and_then(project_name) } else { None };
    // the session's title tells apart sessions in one project
    let session = field("transcript_path").and_then(title::session_title);
    let sub = [project, session].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    platform::show(items::Item { id, title, sub });
}

/// Whether a UserPromptSubmit prompt came from the user, not from another Claude session,
/// a coordinating agent or a background task's notification.
fn typed_by_user(prompt: &str) -> bool {
    const NOT_THE_USER: &[&str] = &[
        "<cross-session-message",
        "Another Claude session sent a message",
        "The coordinator sent a message",
        "<task-notification>",
    ];
    let p = prompt.trim_start();
    !NOT_THE_USER.iter().any(|m| p.starts_with(m))
}

fn print_help() {
    println!(
        "claude-sticky-notify {VERSION} - a Claude Code notification that stays on screen until you check it

Usage:
  claude-sticky-notify install [--no-auto-dismiss]   install and register Claude Code hooks
  claude-sticky-notify uninstall                     remove hooks, settings and the binary
  claude-sticky-notify config [list]                 show settings
  claude-sticky-notify config set <key> <value>      change a setting, e.g. config set language en
  claude-sticky-notify config get|reset [key]        read a setting / restore defaults
  claude-sticky-notify config path                   print the settings file path
  claude-sticky-notify done | ask | dismiss          show / close the banner (used by hooks;
                                                     with hook JSON on stdin, one item per session)
      --text \"...\"      show this text instead of the default
      --no-project      do not show the project name"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean_locales() {
        for s in ["ko", "ko_KR.UTF-8", "ko-KR", "KO_kr", "ko:en_US", "\"ko-KR\""] {
            assert!(is_korean_locale(s), "{s}");
        }
        for s in ["", "C", "C.UTF-8", "en_US.UTF-8", "kok_IN", "POSIX"] {
            assert!(!is_korean_locale(s), "{s}");
        }
    }

    #[test]
    fn only_the_users_prompts() {
        assert!(typed_by_user("fix the build"));
        assert!(typed_by_user("what does <task-notification> mean?"));
        assert!(!typed_by_user("<cross-session-message from=\"a\">done</cross-session-message>"));
        assert!(!typed_by_user("Another Claude session sent a message:\n<cross-session-message>"));
        assert!(!typed_by_user("The coordinator sent a message while you were working:\nhi"));
        assert!(!typed_by_user("\n<task-notification>\n<task-id>x</task-id>"));
    }

    #[test]
    fn project_name_from_cwd() {
        assert_eq!(project_name("C:\\work\\my-app\\").as_deref(), Some("my-app"));
        assert_eq!(project_name("/home/me/my-app").as_deref(), Some("my-app"));
        assert_eq!(project_name("/"), None);
    }
}

/// Reads the JSON a hook passes on stdin, with a time limit in case the pipe never closes.
fn read_stdin_json() -> Option<String> {
    if std::io::stdin().is_terminal() {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::stdin().read_to_string(&mut s);
        let _ = tx.send(s);
    });
    rx.recv_timeout(Duration::from_millis(400)).ok().filter(|s| !s.trim().is_empty())
}

fn project_name(cwd: &str) -> Option<String> {
    cwd.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

// ───────────────────────────── Windows (Win32 called directly) ─────────────────────────────
#[cfg(windows)]
mod platform {
    #![allow(non_snake_case, clippy::upper_case_acronyms)]
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type HWND = *mut c_void;
    type HANDLE = *mut c_void;
    type WndProc = unsafe extern "system" fn(HWND, u32, usize, isize) -> isize;
    type WinEventProc = unsafe extern "system" fn(HANDLE, u32, HWND, i32, i32, u32, u32);

    #[repr(C)]
    struct WNDCLASSEXW {
        cbSize: u32,
        style: u32,
        lpfnWndProc: Option<WndProc>,
        cbClsExtra: i32,
        cbWndExtra: i32,
        hInstance: HANDLE,
        hIcon: HANDLE,
        hCursor: HANDLE,
        hbrBackground: HANDLE,
        lpszMenuName: *const u16,
        lpszClassName: *const u16,
        hIconSm: HANDLE,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct POINT {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct MSG {
        hwnd: HWND,
        message: u32,
        wParam: usize,
        lParam: isize,
        time: u32,
        pt: POINT,
        lPrivate: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct PAINTSTRUCT {
        hdc: HANDLE,
        fErase: i32,
        rcPaint: RECT,
        fRestore: i32,
        fIncUpdate: i32,
        rgbReserved: [u8; 32],
    }
    #[repr(C)]
    #[derive(Default)]
    struct MONITORINFO {
        cbSize: u32,
        rcMonitor: RECT,
        rcWork: RECT,
        dwFlags: u32,
    }
    #[repr(C)]
    struct COPYDATASTRUCT {
        dwData: usize,
        cbData: u32,
        lpData: *const c_void,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
        fn CreateWindowExW(ex: u32, cls: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: HANDLE, inst: HANDLE, param: *mut c_void) -> HWND;
        fn DefWindowProcW(h: HWND, m: u32, w: usize, l: isize) -> isize;
        fn GetMessageW(msg: *mut MSG, h: HWND, a: u32, b: u32) -> i32;
        fn TranslateMessage(msg: *const MSG) -> i32;
        fn DispatchMessageW(msg: *const MSG) -> isize;
        fn PostQuitMessage(code: i32);
        fn DestroyWindow(h: HWND) -> i32;
        fn FindWindowW(cls: *const u16, name: *const u16) -> HWND;
        fn SendMessageW(h: HWND, m: u32, w: usize, l: isize) -> isize;
        fn PostMessageW(h: HWND, m: u32, w: usize, l: isize) -> i32;
        fn InvalidateRect(h: HWND, r: *const RECT, erase: i32) -> i32;
        fn BeginPaint(h: HWND, ps: *mut PAINTSTRUCT) -> HANDLE;
        fn EndPaint(h: HWND, ps: *const PAINTSTRUCT) -> i32;
        fn GetClientRect(h: HWND, r: *mut RECT) -> i32;
        fn SetWindowPos(h: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn LoadCursorW(inst: HANDLE, name: *const u16) -> HANDLE;
        fn GetForegroundWindow() -> HWND;
        fn MonitorFromWindow(h: HWND, flags: u32) -> HANDLE;
        fn GetMonitorInfoW(m: HANDLE, mi: *mut MONITORINFO) -> i32;
        fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
        fn GetDC(h: HWND) -> HANDLE;
        fn ReleaseDC(h: HWND, dc: HANDLE) -> i32;
        fn DrawTextW(dc: HANDLE, s: *const u16, n: i32, r: *mut RECT, fmt: u32) -> i32;
        fn FillRect(dc: HANDLE, r: *const RECT, br: HANDLE) -> i32;
        fn SetWindowRgn(h: HWND, rgn: HANDLE, redraw: i32) -> i32;
        fn SetTimer(h: HWND, id: usize, ms: u32, f: *const c_void) -> usize;
        fn KillTimer(h: HWND, id: usize) -> i32;
        fn SetCapture(h: HWND) -> HWND;
        fn ReleaseCapture() -> i32;
        fn ClientToScreen(h: HWND, p: *mut POINT) -> i32;
        fn GetWindowRect(h: HWND, r: *mut RECT) -> i32;
        fn GetWindowLongW(h: HWND, index: i32) -> i32;
        fn GetAncestor(h: HWND, flags: u32) -> HWND;
        fn SetWinEventHook(min: u32, max: u32, module: HANDLE, f: WinEventProc, pid: u32, tid: u32, flags: u32) -> HANDLE;
        fn SetLayeredWindowAttributes(h: HWND, key: u32, alpha: u8, flags: u32) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateFontW(h: i32, w: i32, esc: i32, orient: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, outprec: u32, clipprec: u32, quality: u32, pitch: u32, face: *const u16) -> HANDLE;
        fn SelectObject(dc: HANDLE, obj: HANDLE) -> HANDLE;
        fn DeleteObject(obj: HANDLE) -> i32;
        fn SetTextColor(dc: HANDLE, c: u32) -> u32;
        fn SetBkMode(dc: HANDLE, mode: i32) -> i32;
        fn CreateSolidBrush(c: u32) -> HANDLE;
        fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> HANDLE;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(h: HWND, attr: u32, val: *const c_void, size: u32) -> i32;
    }
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(m: HANDLE, kind: u32, x: *mut u32, y: *mut u32) -> i32;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> HANDLE;
        fn GetCurrentProcess() -> HANDLE;
        fn SetProcessWorkingSetSize(p: HANDLE, min: usize, max: usize) -> i32;
        fn GetStdHandle(id: u32) -> HANDLE;
        fn SetStdHandle(id: u32, h: *mut c_void) -> i32;
        fn AttachConsole(pid: u32) -> i32;
        fn SetHandleInformation(h: HANDLE, mask: u32, flags: u32) -> i32;
        fn GetUserDefaultUILanguage() -> u16;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, size: *mut u32) -> i32;
    }

    #[link(name = "imm32")]
    unsafe extern "system" {
        fn ImmDisableIME(thread: u32) -> i32;
    }

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x8;
    const WS_EX_TOOLWINDOW: u32 = 0x80;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const LWA_ALPHA: u32 = 0x2;
    const WM_MOUSEMOVE: u32 = 0x200;
    const WM_LBUTTONDOWN: u32 = 0x201;
    const WM_CAPTURECHANGED: u32 = 0x215;
    const SWP_NOZORDER: u32 = 0x4;
    const WM_DESTROY: u32 = 0x02;
    const WM_PAINT: u32 = 0x0F;
    const WM_CLOSE: u32 = 0x10;
    const WM_ERASEBKGND: u32 = 0x14;
    const WM_MOUSEACTIVATE: u32 = 0x21;
    const WM_COPYDATA: u32 = 0x4A;
    const WM_TIMER: u32 = 0x113;
    const WM_LBUTTONUP: u32 = 0x202;
    const WM_RBUTTONUP: u32 = 0x205;
    const WM_DPICHANGED: u32 = 0x2E0;
    const MA_NOACTIVATE: isize = 3;
    const SWP_NOSIZE: u32 = 0x1;
    const SWP_NOMOVE: u32 = 0x2;
    const SWP_NOACTIVATE: u32 = 0x10;
    const SWP_SHOWWINDOW: u32 = 0x40;
    const DT_VCENTER: u32 = 0x4;
    const DT_SINGLELINE: u32 = 0x20;
    const DT_CALCRECT: u32 = 0x400;
    const DT_NOPREFIX: u32 = 0x800;
    const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
    const EVENT_SYSTEM_FOREGROUND: u32 = 0x3;
    const EVENT_OBJECT_SHOW: u32 = 0x8002;
    const WINEVENT_SKIPOWNPROCESS: u32 = 0x2; // and WINEVENT_OUTOFCONTEXT (0): runs in our message loop
    const GWL_EXSTYLE: i32 = -20;
    const GA_ROOT: u32 = 2;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_ROUND: u32 = 2;
    const IDC_HAND: usize = 32649;
    const COPYDATA_TAG: usize = 0x434C_4F44; // "CLOD"
    const RAISE_TIMER: usize = 1;
    const TRIM_TIMER: usize = 2;

    /// COLORREF (0x00BBGGRR)
    fn rgb(c: crate::theme::Rgb) -> u32 {
        c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16
    }

    /// The banner colors, chosen once per banner.
    fn pal() -> &'static crate::theme::Palette {
        static PAL: std::sync::OnceLock<&'static crate::theme::Palette> = std::sync::OnceLock::new();
        PAL.get_or_init(|| crate::theme::palette(apps_use_dark_theme))
    }

    /// Settings > Personalization > Colors > "Choose your app mode": Dark.
    fn apps_use_dark_theme() -> bool {
        const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
        const RRF_RT_REG_DWORD: u32 = 0x10;
        let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let value = wide("AppsUseLightTheme");
        let (mut data, mut size) = (1u32, 4u32);
        let ok = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&mut data as *mut u32).cast(), &mut size)
        } == 0;
        ok && data == 0
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn hwnd_topmost() -> HWND {
        -1isize as HWND
    }

    /// The game in front while one runs in exclusive full screen (its screen flickers on
    /// Alt+Tab). Raising any window over it throws the game out of full screen, so the banner
    /// waits below it. Borderless full-screen windows are not affected and keep it on top.
    unsafe fn exclusive_fullscreen() -> Option<HWND> {
        unsafe {
            let mut state = 0;
            if SHQueryUserNotificationState(&mut state) < 0 || state != QUNS_RUNNING_D3D_FULL_SCREEN {
                return None;
            }
            let fg = GetForegroundWindow();
            (!fg.is_null()).then_some(fg)
        }
    }

    /// Another topmost window came to the front or appeared (it may cover the banner), or the
    /// foreground changed while the banner waits below a full-screen game: raise the banner a
    /// moment later, by when a game going full screen is reported as such.
    unsafe extern "system" fn on_win_event(_: HANDLE, event: u32, w: HWND, object: i32, child: i32, _: u32, _: u32) {
        unsafe {
            if w.is_null() || object != 0 || child != 0 {
                return; // only whole windows (OBJID_WINDOW, CHILDID_SELF)
            }
            let topmost = GetAncestor(w, GA_ROOT) == w && GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let behind = ST.with(|s| s.try_borrow().is_ok_and(|s| s.behind));
            if topmost || (behind && event == EVENT_SYSTEM_FOREGROUND) {
                let me = FindWindowW(class_name().as_ptr(), null());
                if !me.is_null() {
                    SetTimer(me, RAISE_TIMER, 250, null());
                }
            }
        }
    }

    /// Puts the banner above other topmost windows, or just below a game in exclusive full screen.
    unsafe fn restack(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, flags: u32) {
        unsafe {
            let full = exclusive_fullscreen();
            let behind = ST.with(|s| std::mem::replace(&mut s.borrow_mut().behind, full.is_some()));
            // once below, leave the z-order alone: every change pokes the game
            let flags = if full.is_some() && behind { flags | SWP_NOZORDER } else { flags };
            SetWindowPos(hwnd, full.unwrap_or(hwnd_topmost()), x, y, w, h, flags | SWP_NOACTIVATE);
        }
    }
    fn class_name() -> Vec<u16> {
        wide("ClaudeStickyNotify")
    }

    use crate::items::{Item, Msg};

    /// One visible row: a session's notification, measured for the current fonts.
    struct Row {
        title: Vec<u16>,
        sub: Vec<u16>,
        w_title: i32,
    }

    #[derive(Default)]
    struct State {
        items: crate::items::Items,
        rows: Vec<Row>,
        /// "+N" when more items than rows
        more: Vec<u16>,
        /// "dismiss", at the right end of every row
        hint: Vec<u16>,
        w_hint: i32,
        dpi: u32,
        f_icon: HANDLE,
        f_title: HANDLE,
        f_sub: HANDLE,
        bg: HANDLE,
        line: HANDLE,
        w_icon: i32,
        row_h: i32,
        dwm_round: bool,
        /// Which faces the current fonts use (Korean text gets Malgun Gothic).
        faces: Option<(bool, bool)>,
        /// Saved position (fractions of the work area), None for top center.
        pos: Option<(f64, f64)>,
        /// Dragged during this banner's life: stay on the monitor it was dragged to.
        dragged: bool,
        drag: Option<Drag>,
        /// Kept below a game in exclusive full screen (see `exclusive_fullscreen`).
        behind: bool,
    }

    /// A press on the banner: becomes a drag once the pointer moves far enough.
    struct Drag {
        start: POINT,
        origin: POINT,
        moving: bool,
    }

    /// Hangul (or other CJK) text looks best in Malgun Gothic; Latin text in Segoe UI.
    fn wants_cjk_font(s: &str) -> bool {
        s.chars().any(|c| matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0xD7FF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF))
    }

    /// Korean Windows display language (primary language id 0x12).
    pub fn os_prefers_korean() -> bool {
        unsafe { GetUserDefaultUILanguage() & 0x3FF == 0x12 }
    }
    thread_local!(static ST: RefCell<State> = RefCell::new(State::default()));

    // ── entry points called by hooks ──

    pub fn show(item: Item) {
        let payload = Msg::Show(item).encode();
        if forward(&payload) {
            return;
        }
        spawn_detached(&payload);
    }

    /// A GUI-subsystem exe has no console: attach to the parent's, so output shows when run from a
    /// terminal (redirected pipes and files are used as they are).
    pub fn attach_console() {
        use std::os::windows::io::IntoRawHandle;
        const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
        const STD_ERROR_HANDLE: u32 = -12i32 as u32;
        unsafe {
            if !GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
                return;
            }
            if AttachConsole(u32::MAX) == 0 {
                return;
            }
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
                let h = f.into_raw_handle();
                SetStdHandle(STD_OUTPUT_HANDLE, h);
                SetStdHandle(STD_ERROR_HANDLE, h);
            }
            println!(); // so the shell prompt starts on a new line
        }
    }

    /// `Some(id)` removes that session's item; `None` closes the banner.
    pub fn dismiss(id: Option<String>) {
        if let Some(id) = id {
            forward(&Msg::Dismiss(Some(id)).encode());
            return;
        }
        let cls = class_name();
        unsafe {
            let h = FindWindowW(cls.as_ptr(), null());
            if !h.is_null() {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
        }
    }

    /// Sends the message to the banner that is already open, if any.
    fn forward(payload: &str) -> bool {
        let cls = class_name();
        unsafe {
            let h = FindWindowW(cls.as_ptr(), null());
            if h.is_null() {
                return false;
            }
            let data: Vec<u16> = payload.encode_utf16().collect();
            let cds = COPYDATASTRUCT { dwData: COPYDATA_TAG, cbData: (data.len() * 2) as u32, lpData: data.as_ptr().cast() };
            SendMessageW(h, WM_COPYDATA, 0, &cds as *const _ as isize);
        }
        true
    }

    fn spawn_detached(payload: &str) {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let Ok(exe) = std::env::current_exe() else { return };
        // Inherited, the hook's stdin/stdout/stderr pipes would stay open until the banner closes, and
        // Claude Code (waiting for EOF) would wait for the hook: don't inherit them.
        const HANDLE_FLAG_INHERIT: u32 = 0x1;
        for id in [-10i32, -11, -12] {
            unsafe {
                let h = GetStdHandle(id as u32);
                if !h.is_null() && h as isize != -1 {
                    SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
                }
            }
        }
        let mk = || {
            let mut c = Command::new(&exe);
            c.arg("--show").arg(payload).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            c
        };
        // try breakaway first, so the banner survives when the hook's job object is cleaned up
        if mk().creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB).spawn().is_err() {
            let _ = mk().creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).spawn();
        }
    }

    // ── banner window ──

    pub fn run_overlay(payload: &str) {
        unsafe {
            SetProcessDpiAwarenessContext(-4); // PER_MONITOR_AWARE_V2
            ImmDisableIME(u32::MAX); // don't load IME/TSF DLLs: there is no text input
            if forward(payload) {
                return; // two hooks ran at once
            }
            let Some(msg) = Msg::decode(payload) else { return };
            ST.with(|s| s.borrow_mut().items = crate::items::Items::new(crate::config::rows()));
            if !ST.with(|s| s.borrow_mut().items.apply(msg)) {
                return;
            }

            let inst = GetModuleHandleW(null());
            let cls = class_name();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: inst,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_HAND as *const u16),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: cls.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);
            let title = wide("Claude Code");
            let opacity = crate::config::opacity();
            let layered = if opacity < 1.0 { WS_EX_LAYERED } else { 0 };
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | layered,
                cls.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                inst,
                null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            if layered != 0 {
                SetLayeredWindowAttributes(hwnd, 0, (opacity * 255.0).round() as u8, LWA_ALPHA);
            }
            let pref = DWMWCP_ROUND;
            let ok = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&pref as *const u32).cast(), 4) >= 0;
            let border = rgb(pal().border);
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&border as *const u32).cast(), 4);
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.dwm_round = ok;
                s.pos = crate::config::position();
                s.bg = CreateSolidBrush(rgb(pal().bg));
                s.line = CreateSolidBrush(rgb(pal().line));
            });
            layout(hwnd);
            // raise the banner again only when another topmost window may have covered it
            for event in [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_SHOW] {
                SetWinEventHook(event, event, null_mut(), on_win_event, 0, 0, WINEVENT_SKIPOWNPROCESS);
            }
            SetTimer(hwnd, TRIM_TIMER, 500, null());

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe fn make_font(px: i32, weight: i32, face: &str) -> HANDLE {
        let f = wide(face);
        unsafe { CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5 /* CLEARTYPE */, 0, f.as_ptr()) }
    }

    unsafe fn text_width(dc: HANDLE, font: HANDLE, s: &[u16]) -> i32 {
        let mut r = RECT::default();
        unsafe {
            SelectObject(dc, font);
            DrawTextW(dc, s.as_ptr(), s.len() as i32, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        }
        r.right - r.left
    }

    const ICON: &str = "\u{273B}"; // ✻

    /// Sizes the banner (one row per session, newest on top) and places it on the monitor
    /// of the foreground window, or the one it was dragged to: top center, or at the saved
    /// position.
    unsafe fn layout(hwnd: HWND) {
        unsafe {
            let fg = GetForegroundWindow();
            let mon = if ST.with(|s| s.borrow().dragged) {
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
            } else if fg.is_null() {
                MonitorFromWindow(null_mut(), MONITOR_DEFAULTTOPRIMARY)
            } else {
                MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST)
            };
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(mon, &mut mi);
            let (mut dx, mut dy) = (96u32, 96u32);
            if GetDpiForMonitor(mon, 0, &mut dx, &mut dy) < 0 {
                dx = 96;
            }
            let sc = |v: i32| v * dx as i32 / 96;

            let (w, h, round) = ST.with(|s| {
                let mut s = s.borrow_mut();
                let visible = s.items.visible().to_vec();
                let more = s.items.more_label();
                let hint = crate::texts().hint;
                let faces = (visible.iter().any(|i| wants_cjk_font(&i.title)), wants_cjk_font(hint) || visible.iter().any(|i| wants_cjk_font(&i.sub)));
                if s.dpi != dx || s.faces != Some(faces) {
                    for f in [s.f_icon, s.f_title, s.f_sub] {
                        if !f.is_null() {
                            DeleteObject(f);
                        }
                    }
                    let face = |cjk: bool| if cjk { "Malgun Gothic" } else { "Segoe UI" };
                    s.f_icon = make_font(sc(17), 400, "Segoe UI Symbol");
                    s.f_title = make_font(sc(15), if faces.0 { 700 } else { 600 }, face(faces.0));
                    s.f_sub = make_font(sc(12), 400, face(faces.1));
                    s.dpi = dx;
                    s.faces = Some(faces);
                }
                let dc = GetDC(hwnd);
                let icon: Vec<u16> = ICON.encode_utf16().collect();
                s.w_icon = text_width(dc, s.f_icon, &icon);
                s.hint = hint.encode_utf16().collect();
                s.w_hint = text_width(dc, s.f_sub, &s.hint);
                let mut w = 0;
                let mut rows = Vec::with_capacity(visible.len());
                for item in &visible {
                    let title: Vec<u16> = item.title.encode_utf16().collect();
                    let sub: Vec<u16> = item.sub.encode_utf16().collect();
                    let w_title = text_width(dc, s.f_title, &title);
                    let w_sub = if sub.is_empty() { 0 } else { text_width(dc, s.f_sub, &sub) };
                    let gap_sub = if w_sub > 0 { sc(14) } else { 0 };
                    w = w.max(sc(18) + s.w_icon + sc(8) + w_title + gap_sub + w_sub + sc(14) + s.w_hint + sc(20));
                    rows.push(Row { title, sub, w_title });
                }
                ReleaseDC(hwnd, dc);
                s.rows = rows;
                s.more = more.map(|m| m.encode_utf16().collect()).unwrap_or_default();
                s.row_h = sc(42);
                let footer = if s.more.is_empty() { 0 } else { sc(24) };
                (w, s.row_h * s.rows.len() as i32 + footer, !s.dwm_round)
            });

            let (x, y) = crate::place::place(area(&mi.rcWork), w as f64, h as f64, ST.with(|s| s.borrow().pos), sc(14) as f64);
            let (x, y) = (x as i32, y as i32);
            restack(hwnd, x, y, w, h, SWP_SHOWWINDOW);
            if round {
                // no DWM rounded corners (Windows 10)
                let r = sc(16);
                SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r), 1);
            }
            InvalidateRect(hwnd, null(), 0);
        }
    }

    unsafe fn paint(hwnd: HWND) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            ST.with(|s| {
                let s = s.borrow();
                let sc = |v: i32| v * s.dpi as i32 / 96;
                FillRect(dc, &rc, s.bg);
                SetBkMode(dc, 1); // TRANSPARENT
                let fmt = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
                let icon: Vec<u16> = ICON.encode_utf16().collect();
                let text_x = sc(18) + s.w_icon + sc(8);
                let divider = |top: i32| {
                    let r = RECT { left: sc(14), top, right: rc.right - sc(14), bottom: top + sc(1).max(1) };
                    FillRect(dc, &r, s.line);
                };

                for (i, row) in s.rows.iter().enumerate() {
                    let top = i as i32 * s.row_h;
                    let bottom = top + s.row_h;
                    if i > 0 {
                        divider(top);
                    }
                    SelectObject(dc, s.f_icon);
                    SetTextColor(dc, rgb(pal().icon));
                    let mut r = RECT { left: sc(18), top, right: sc(18) + s.w_icon, bottom: bottom - sc(1) };
                    DrawTextW(dc, icon.as_ptr(), icon.len() as i32, &mut r, fmt);

                    SelectObject(dc, s.f_title);
                    SetTextColor(dc, rgb(pal().fg));
                    let mut r = RECT { left: text_x, top, right: text_x + row.w_title, bottom };
                    DrawTextW(dc, row.title.as_ptr(), row.title.len() as i32, &mut r, fmt);

                    if !row.sub.is_empty() {
                        SelectObject(dc, s.f_sub);
                        SetTextColor(dc, rgb(pal().fg_dim));
                        let x = text_x + row.w_title + sc(14);
                        let mut r = RECT { left: x, top, right: rc.right, bottom };
                        DrawTextW(dc, row.sub.as_ptr(), row.sub.len() as i32, &mut r, fmt);
                    }
                    SelectObject(dc, s.f_sub);
                    SetTextColor(dc, rgb(pal().fg_dim));
                    let right = rc.right - sc(20);
                    let mut r = RECT { left: right - s.w_hint, top, right, bottom };
                    DrawTextW(dc, s.hint.as_ptr(), s.hint.len() as i32, &mut r, fmt);
                }
                if !s.more.is_empty() {
                    let top = s.rows.len() as i32 * s.row_h;
                    divider(top);
                    SelectObject(dc, s.f_sub);
                    SetTextColor(dc, rgb(pal().fg_dim));
                    let mut r = RECT { left: text_x, top, right: rc.right, bottom: rc.bottom };
                    DrawTextW(dc, s.more.as_ptr(), s.more.len() as i32, &mut r, fmt);
                }
            });
            EndPaint(hwnd, &ps);
        }
    }

    /// The pointer position of a mouse message, in screen coordinates.
    unsafe fn screen_point(hwnd: HWND, lp: isize) -> POINT {
        let mut p = POINT { x: (lp & 0xFFFF) as u16 as i16 as i32, y: ((lp >> 16) & 0xFFFF) as u16 as i16 as i32 };
        unsafe { ClientToScreen(hwnd, &mut p) };
        p
    }

    fn area(r: &RECT) -> crate::place::Rect {
        crate::place::Rect { x: r.left as f64, y: r.top as f64, w: (r.right - r.left) as f64, h: (r.bottom - r.top) as f64 }
    }

    /// Saves where the banner was dropped, relative to the work area of its monitor.
    unsafe fn save_position(hwnd: HWND) {
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
            let (fx, fy) = crate::place::fractions(area(&mi.rcWork), r.left as f64, r.top as f64, (r.right - r.left) as f64);
            crate::config::save_position(fx, fy);
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.pos = Some((fx, fy));
                s.dragged = true;
            });
        }
    }

    /// After the items changed: close when none are left, otherwise lay out again.
    unsafe fn refresh(hwnd: HWND, any_left: bool) {
        unsafe {
            if any_left {
                layout(hwnd);
            } else {
                DestroyWindow(hwnd);
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
        unsafe {
            match msg {
                WM_PAINT => {
                    paint(hwnd);
                    0
                }
                WM_ERASEBKGND => 1,
                WM_MOUSEACTIVATE => MA_NOACTIVATE,
                WM_LBUTTONDOWN => {
                    // the press may become a drag (move the banner) or stay a click
                    let start = screen_point(hwnd, lp);
                    let mut r = RECT::default();
                    GetWindowRect(hwnd, &mut r);
                    ST.with(|s| s.borrow_mut().drag = Some(Drag { start, origin: POINT { x: r.left, y: r.top }, moving: false }));
                    SetCapture(hwnd);
                    0
                }
                WM_MOUSEMOVE => {
                    let p = screen_point(hwnd, lp);
                    let to = ST.with(|s| {
                        let mut s = s.borrow_mut();
                        let scale = s.dpi.max(96) as f64 / 96.0;
                        let d = s.drag.as_mut()?;
                        let (dx, dy) = (p.x - d.start.x, p.y - d.start.y);
                        d.moving = d.moving || crate::place::is_drag(dx as f64, dy as f64, scale);
                        d.moving.then_some((d.origin.x + dx, d.origin.y + dy))
                    });
                    if let Some((x, y)) = to {
                        SetWindowPos(hwnd, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                    0
                }
                WM_CAPTURECHANGED => {
                    // capture lost without a button release (e.g. another window took it)
                    let dropped = ST.with(|s| s.borrow_mut().drag.take()).is_some_and(|d| d.moving);
                    if dropped {
                        save_position(hwnd);
                        layout(hwnd);
                    }
                    0
                }
                WM_LBUTTONUP => {
                    let drag = ST.with(|s| s.borrow_mut().drag.take());
                    ReleaseCapture(); // WM_CAPTURECHANGED finds no drag left
                    if drag.is_some_and(|d| d.moving) {
                        // dropped: remember the place, and re-fit fonts to that monitor's DPI
                        save_position(hwnd);
                        layout(hwnd);
                        return 0;
                    }
                    // a click removes that row's item (the "+N" line does nothing)
                    let y = ((lp >> 16) & 0xFFFF) as u16 as i16 as i32;
                    let left = ST.with(|s| {
                        let mut s = s.borrow_mut();
                        let row = (y / s.row_h.max(1)).max(0) as usize;
                        s.items.remove_row(row)
                    });
                    refresh(hwnd, left);
                    0
                }
                WM_RBUTTONUP => {
                    DestroyWindow(hwnd); // right-click clears everything
                    0
                }
                WM_COPYDATA => {
                    let cds = &*(lp as *const COPYDATASTRUCT);
                    if cds.dwData != COPYDATA_TAG || cds.lpData.is_null() {
                        return 0;
                    }
                    let data = std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2);
                    let Some(m) = Msg::decode(&String::from_utf16_lossy(data)) else { return 0 };
                    let left = ST.with(|s| s.borrow_mut().items.apply(m));
                    refresh(hwnd, left);
                    1
                }
                WM_TIMER if wp == RAISE_TIMER => {
                    KillTimer(hwnd, RAISE_TIMER);
                    restack(hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                    0
                }
                WM_TIMER if wp == TRIM_TIMER => {
                    // after the first paint, hand back pages only used at startup to keep memory low
                    KillTimer(hwnd, TRIM_TIMER);
                    SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                    0
                }
                WM_DPICHANGED => 0, // layout() already uses the target monitor's DPI
                WM_DESTROY => {
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }
}

// ─────────────────────────── macOS / Linux ───────────────────────────
#[cfg(unix)]
mod unix;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;

#[cfg(all(unix, not(target_os = "macos")))]
#[path = "linux.rs"]
mod platform;
