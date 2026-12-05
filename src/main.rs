//! claude-sticky-notify
//!
//! A Claude Code notification that stays on screen until you check it.
//! Run from Claude Code hooks (Stop / Notification / PreToolUse), it shows a Claude-colored
//! banner at the top center of the screen until it is clicked.
//!
//!   claude-sticky-notify install     copy itself to ~/.claude/bin and register the hooks
//!   claude-sticky-notify uninstall   remove the hooks, settings and binary
//!   claude-sticky-notify config      show or change settings (see config.rs)
//!   claude-sticky-notify done | ask  show the banner
//!   claude-sticky-notify dismiss     close the banner
//!
//! Not resident: the hook process exits right away and a detached child process shows the
//! window, exiting when it is closed. If a banner is already up, only its text is updated.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod config;
mod install;
mod json;

use std::io::{IsTerminal, Read};
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Banner texts in one language.
struct Texts {
    done: &'static str,
    ask: &'static str,
    hint: &'static str,
}

const EN: Texts = Texts { done: "Task complete", ask: "Waiting for your response", hint: "click to dismiss" };
const KO: Texts = Texts { done: "작업이 종료됐습니다", ask: "질문에 응답해주세요", hint: "클릭하여 닫기" };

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

    // 내부용: 분리된 자식 프로세스가 실제 창을 띄움
    if first == "--show" {
        let payload = args.get(1).cloned().unwrap_or_default();
        platform::run_overlay(&payload);
        return;
    }

    // 사람이 터미널에서 실행하는 명령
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

    if mode == "dismiss" {
        platform::dismiss();
        return;
    }

    let t = texts();
    let title = custom.unwrap_or_else(|| (if mode == "ask" { t.ask } else { t.done }).to_string());
    let project = if with_project {
        read_stdin_json()
            .and_then(|s| json::Json::parse(&s).ok())
            .and_then(|j| j.get("cwd").and_then(json::Json::as_str).and_then(project_name))
    } else {
        None
    };
    let sub = match project {
        Some(p) => format!("{p} · {}", t.hint),
        None => t.hint.to_string(),
    };
    platform::show(&title, &sub);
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
  claude-sticky-notify done | ask | dismiss          show / close the banner (used by hooks)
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
    fn project_name_from_cwd() {
        assert_eq!(project_name("C:\\work\\my-app\\").as_deref(), Some("my-app"));
        assert_eq!(project_name("/home/me/my-app").as_deref(), Some("my-app"));
        assert_eq!(project_name("/"), None);
    }
}

/// 훅이 stdin으로 넘기는 JSON을 읽음. 파이프가 닫히지 않아도 멈추지 않도록 시간 제한을 둠.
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

// ───────────────────────────── Windows (Win32 직접 호출) ─────────────────────────────
#[cfg(windows)]
mod platform {
    #![allow(non_snake_case, clippy::upper_case_acronyms)]
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type HWND = *mut c_void;
    type HANDLE = *mut c_void;
    type WndProc = unsafe extern "system" fn(HWND, u32, usize, isize) -> isize;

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
    #[link(name = "imm32")]
    unsafe extern "system" {
        fn ImmDisableIME(thread: u32) -> i32;
    }

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x8;
    const WS_EX_TOOLWINDOW: u32 = 0x80;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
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
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_ROUND: u32 = 2;
    const IDC_HAND: usize = 32649;
    const COPYDATA_TAG: usize = 0x434C_4F44; // "CLOD"
    const TOPMOST_TIMER: usize = 1;
    const TRIM_TIMER: usize = 2;

    // 색상 (COLORREF = 0x00BBGGRR). Claude 오렌지 #D97757
    const BG: u32 = rgb(0xD9, 0x77, 0x57);
    const FG: u32 = rgb(0xFF, 0xFF, 0xFF);
    const FG_DIM: u32 = rgb(0xFB, 0xE1, 0xD6);

    const fn rgb(r: u32, g: u32, b: u32) -> u32 {
        r | (g << 8) | (b << 16)
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn hwnd_topmost() -> HWND {
        -1isize as HWND
    }
    fn class_name() -> Vec<u16> {
        wide("ClaudeStickyNotify")
    }

    #[derive(Default)]
    struct State {
        title: Vec<u16>,
        sub: Vec<u16>,
        dpi: u32,
        f_icon: HANDLE,
        f_title: HANDLE,
        f_sub: HANDLE,
        bg: HANDLE,
        w_icon: i32,
        w_title: i32,
        dwm_round: bool,
        /// Which faces the current fonts use (Korean text gets Malgun Gothic).
        faces: Option<(bool, bool)>,
    }

    /// Hangul (or other CJK) text looks best in Malgun Gothic; Latin text in Segoe UI.
    fn wants_cjk_font(s: &[u16]) -> bool {
        s.iter().any(|&c| (0x1100..=0x11FF).contains(&c) || (0x2E80..=0xD7FF).contains(&c) || (0xF900..=0xFAFF).contains(&c) || (0xFF00..=0xFFEF).contains(&c))
    }

    /// Korean Windows display language (primary language id 0x12).
    pub fn os_prefers_korean() -> bool {
        unsafe { GetUserDefaultUILanguage() & 0x3FF == 0x12 }
    }
    thread_local!(static ST: RefCell<State> = RefCell::new(State::default()));

    fn set_payload(st: &mut State, payload: &str) {
        let (t, s) = payload.split_once('\n').unwrap_or((payload, ""));
        st.title = t.encode_utf16().collect();
        st.sub = s.encode_utf16().collect();
    }

    // ── 훅에서 호출되는 진입점 ──

    pub fn show(title: &str, sub: &str) {
        let payload = format!("{title}\n{sub}");
        if forward(&payload) {
            return;
        }
        spawn_detached(&payload);
    }

    /// GUI 서브시스템 exe라 콘솔이 없으므로, 터미널에서 실행했을 때 출력이 보이도록 부모 콘솔에 연결.
    /// (파이프/파일로 리디렉션된 경우에는 그대로 사용)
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
            println!(); // 셸 프롬프트 뒤에 이어 붙지 않도록
        }
    }

    pub fn dismiss() {
        let cls = class_name();
        unsafe {
            let h = FindWindowW(cls.as_ptr(), null());
            if !h.is_null() {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
        }
    }

    /// 이미 떠 있는 오버레이가 있으면 문구만 갱신.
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
        // 훅이 넘겨준 stdin/stdout/stderr 파이프가 자식에게 상속되면, 배너가 닫힐 때까지 파이프가
        // 열려 있어 Claude Code(출력 EOF를 기다림)가 훅 종료를 기다리게 된다 → 상속 금지.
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
        // 훅 프로세스가 Job 객체로 정리되어도 오버레이가 살아남도록 breakaway를 먼저 시도
        if mk().creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB).spawn().is_err() {
            let _ = mk().creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).spawn();
        }
    }

    // ── 오버레이 창 ──

    pub fn run_overlay(payload: &str) {
        unsafe {
            SetProcessDpiAwarenessContext(-4); // PER_MONITOR_AWARE_V2
            ImmDisableIME(u32::MAX); // 입력기(IME/TSF) DLL 로드 방지 — 텍스트 입력이 없으므로 불필요
            if forward(payload) {
                return; // 동시에 두 훅이 실행된 경우
            }
            ST.with(|s| set_payload(&mut s.borrow_mut(), payload));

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
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
            let pref = DWMWCP_ROUND;
            let ok = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&pref as *const u32).cast(), 4) >= 0;
            let border = BG;
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&border as *const u32).cast(), 4);
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.dwm_round = ok;
                s.bg = CreateSolidBrush(BG);
            });
            layout(hwnd);
            SetTimer(hwnd, TOPMOST_TIMER, 3000, null());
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

    /// 포그라운드 창이 있는 모니터의 상단 중앙에 배치하고 크기를 다시 계산.
    unsafe fn layout(hwnd: HWND) {
        unsafe {
            let fg = GetForegroundWindow();
            let mon = if fg.is_null() { MonitorFromWindow(null_mut(), MONITOR_DEFAULTTOPRIMARY) } else { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(mon, &mut mi);
            let (mut dx, mut dy) = (96u32, 96u32);
            if GetDpiForMonitor(mon, 0, &mut dx, &mut dy) < 0 {
                dx = 96;
            }
            let sc = |v: i32| v * dx as i32 / 96;

            let (w, h, round) = ST.with(|s| {
                let mut s = s.borrow_mut();
                let faces = (wants_cjk_font(&s.title), wants_cjk_font(&s.sub));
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
                s.w_title = text_width(dc, s.f_title, &s.title);
                let w_sub = if s.sub.is_empty() { 0 } else { text_width(dc, s.f_sub, &s.sub) };
                ReleaseDC(hwnd, dc);
                let gap_sub = if w_sub > 0 { sc(14) } else { 0 };
                let w = sc(18) + s.w_icon + sc(8) + s.w_title + gap_sub + w_sub + sc(20);
                (w, sc(42), !s.dwm_round)
            });

            let work = mi.rcWork;
            let x = work.left + ((work.right - work.left) - w) / 2;
            let y = work.top + sc(14);
            SetWindowPos(hwnd, hwnd_topmost(), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if round {
                // Windows 10 등 DWM 둥근 모서리를 지원하지 않는 경우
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

                let mut x = sc(18);
                let icon: Vec<u16> = ICON.encode_utf16().collect();
                SelectObject(dc, s.f_icon);
                SetTextColor(dc, FG);
                let mut r = RECT { left: x, top: 0, right: x + s.w_icon, bottom: rc.bottom - sc(1) };
                DrawTextW(dc, icon.as_ptr(), icon.len() as i32, &mut r, fmt);
                x += s.w_icon + sc(8);

                SelectObject(dc, s.f_title);
                let mut r = RECT { left: x, top: 0, right: x + s.w_title, bottom: rc.bottom };
                DrawTextW(dc, s.title.as_ptr(), s.title.len() as i32, &mut r, fmt);
                x += s.w_title + sc(14);

                if !s.sub.is_empty() {
                    SelectObject(dc, s.f_sub);
                    SetTextColor(dc, FG_DIM);
                    let mut r = RECT { left: x, top: 0, right: rc.right, bottom: rc.bottom };
                    DrawTextW(dc, s.sub.as_ptr(), s.sub.len() as i32, &mut r, fmt);
                }
            });
            EndPaint(hwnd, &ps);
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
                WM_LBUTTONUP | WM_RBUTTONUP => {
                    DestroyWindow(hwnd);
                    0
                }
                WM_COPYDATA => {
                    let cds = &*(lp as *const COPYDATASTRUCT);
                    if cds.dwData != COPYDATA_TAG || cds.lpData.is_null() {
                        return 0;
                    }
                    let data = std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2);
                    let payload = String::from_utf16_lossy(data);
                    ST.with(|s| set_payload(&mut s.borrow_mut(), &payload));
                    layout(hwnd);
                    1
                }
                WM_TIMER if wp == TOPMOST_TIMER => {
                    // 다른 topmost 창에 가려지지 않도록 주기적으로 맨 위를 재지정
                    SetWindowPos(hwnd, hwnd_topmost(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    0
                }
                WM_TIMER if wp == TRIM_TIMER => {
                    // 첫 렌더링 후 초기화에만 쓰인 페이지를 반환 → 대기 중 메모리 최소화
                    KillTimer(hwnd, TRIM_TIMER);
                    SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                    0
                }
                WM_DPICHANGED => 0, // layout()에서 대상 모니터 DPI로 이미 계산함
                WM_DESTROY => {
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }
}

// ─────────────────── macOS / Linux (임시 구현: OS 기본 알림 사용) ───────────────────
// 추후 네이티브 오버레이(Cocoa NSPanel / X11·Wayland layer-shell)로 업그레이드 예정.
#[cfg(not(windows))]
mod platform {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    fn spawn(mut c: Command) -> bool {
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().is_ok()
    }

    pub fn show(title: &str, sub: &str) {
        #[cfg(target_os = "macos")]
        {
            let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
            // display alert는 사용자가 확인을 누를 때까지 남아 있음
            let script = format!("display alert \"{}\" message \"{}\" as informational", esc(title), esc(sub));
            let mut c = Command::new("osascript");
            c.arg("-e").arg(script);
            spawn(c);
        }
        #[cfg(not(target_os = "macos"))]
        {
            // critical 긴급도 알림은 대부분의 데스크톱에서 닫을 때까지 유지됨.
            // notify-send는 알림을 보내고 바로 끝나므로 종료 코드를 확인: 알림 데몬이 없으면
            // (WSLg, 일부 창 관리자) 실패하므로 zenity 대화상자로 대체.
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
    }

    pub fn dismiss() {}

    pub fn attach_console() {}

    /// Locale environment first (what Claude Code passes to hooks). On macOS, apps started
    /// from Finder often have no LANG, so fall back to the system language list.
    pub fn os_prefers_korean() -> bool {
        for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Some(v) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                let v = v.to_string_lossy();
                // LANGUAGE is a list like "ko:en"; C/POSIX mean "no preference"
                if !matches!(v.as_ref(), "C" | "POSIX") && !v.starts_with("C.") {
                    return super::is_korean_locale(&v);
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let Ok(out) = Command::new("defaults").args(["read", "-g", "AppleLanguages"]).stderr(Stdio::null()).output() {
            // "(\n    \"ko-KR\",\n    \"en-US\"\n)" -> first entry
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(first) = text.trim_start_matches(|c: char| c == '(' || c.is_whitespace()).split([',', '\n']).next() {
                return super::is_korean_locale(first);
            }
        }
        false
    }

    pub fn run_overlay(payload: &str) {
        let (t, s) = payload.split_once('\n').unwrap_or((payload, ""));
        show(t, s);
    }
}
