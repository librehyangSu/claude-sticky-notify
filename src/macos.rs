//! macOS: a native banner drawn with AppKit, called through the Objective-C runtime
//! (no dependencies, like the Win32 back end).
//!
//! The banner is a borderless, non-activating `NSPanel` at status-window level that joins
//! every Space and shows over full-screen apps, so it never takes focus. The process runs as
//! an accessory app (no Dock icon). Later hooks reach it through the socket in `unix.rs`.

use crate::unix::{self, Msg};
use std::cell::RefCell;
use std::ffi::{c_char, c_void};

pub use crate::unix::{attach_console, os_prefers_korean};

pub fn show(title: &str, sub: &str) {
    let payload = format!("{title}\n{sub}");
    if !unix::send(&Msg::Show(payload.clone())) {
        unix::spawn_detached(&payload);
    }
}

pub fn dismiss() {
    unix::send(&Msg::Dismiss);
}

pub fn run_overlay(payload: &str) {
    let msg = || Msg::Show(payload.to_string());
    if unix::send(&msg()) {
        return; // a banner is already up and now shows this text
    }
    if !unix::listen(on_message) {
        unix::send(&msg()); // another hook started a banner at the same moment
        return;
    }
    unsafe { run(payload) }
}

/// Called on the socket thread: hand the message to the main (UI) thread.
fn on_message(msg: Msg) {
    let ctx = Box::into_raw(Box::new(msg));
    unsafe { dispatch_async_f((&raw const _dispatch_main_q).cast(), ctx.cast(), handle_message) }
}

extern "C" fn handle_message(ctx: *mut c_void) {
    let msg = unsafe { Box::from_raw(ctx.cast::<Msg>()) };
    match *msg {
        Msg::Show(p) => unsafe { update(&p) },
        Msg::Dismiss => quit(),
    }
}

fn quit() -> ! {
    unix::cleanup();
    std::process::exit(0)
}

// ── Objective-C runtime ──

type Id = *mut c_void;
type Sel = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(cls: Id);
    fn class_addMethod(cls: Id, name: Sel, imp: *const c_void, types: *const c_char) -> bool;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSFontAttributeName: Id;
    static NSForegroundColorAttributeName: Id;
}
#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}
// libdispatch (part of libSystem)
unsafe extern "C" {
    static _dispatch_main_q: u8;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// `msg![Ret; receiver, "selector:with:", arg => Type, arg => Type]`
/// objc_msgSend must be called through a pointer of the exact method type (arm64 ABI).
macro_rules! msg {
    ($ret:ty; $obj:expr, $sel:literal $(, $a:expr => $t:ty)*) => {{
        let f: unsafe extern "C" fn(Id, Sel $(, $t)*) -> $ret =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        f($obj, sel(concat!($sel, "\0")) $(, $a)*)
    }};
}

unsafe fn sel(name_nul: &str) -> Sel {
    unsafe { sel_registerName(name_nul.as_ptr().cast()) }
}

unsafe fn class(name_nul: &str) -> Id {
    unsafe { objc_getClass(name_nul.as_ptr().cast()) }
}

/// Methods returning an NSRect: on x86_64 a 32-byte struct comes back through
/// objc_msgSend_stret (the C ABI's hidden return pointer); arm64 has no stret variant.
unsafe fn msg_rect(obj: Id, name_nul: &str) -> CGRect {
    unsafe {
        #[cfg(target_arch = "x86_64")]
        let f: unsafe extern "C" fn(Id, Sel) -> CGRect = std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
        #[cfg(not(target_arch = "x86_64"))]
        let f: unsafe extern "C" fn(Id, Sel) -> CGRect = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        f(obj, sel(name_nul))
    }
}

unsafe fn nsstring(s: &str) -> Id {
    const NS_UTF8_STRING_ENCODING: usize = 4;
    unsafe {
        let obj: Id = msg![Id; class("NSString\0"), "alloc"];
        msg![Id; obj, "initWithBytes:length:encoding:", s.as_ptr() => *const u8, s.len() => usize, NS_UTF8_STRING_ENCODING => usize]
    }
}

unsafe fn retain(obj: Id) -> Id {
    unsafe { msg![Id; obj, "retain"] }
}

unsafe fn release(obj: Id) {
    if !obj.is_null() {
        unsafe { msg![(); obj, "release"] }
    }
}

unsafe fn srgb(r: u8, g: u8, b: u8) -> Id {
    let c = |v: u8| v as f64 / 255.0;
    unsafe {
        retain(msg![Id; class("NSColor\0"), "colorWithSRGBRed:green:blue:alpha:", c(r) => f64, c(g) => f64, c(b) => f64, 1.0 => f64])
    }
}

/// Text attributes {font, color}, retained.
unsafe fn attrs(font: Id, color: Id) -> Id {
    unsafe {
        let keys = [NSFontAttributeName, NSForegroundColorAttributeName];
        let values = [font, color];
        let d: Id = msg![Id; class("NSDictionary\0"), "dictionaryWithObjects:forKeys:count:",
            values.as_ptr() => *const Id, keys.as_ptr() => *const Id, 2usize => usize];
        retain(d)
    }
}

unsafe fn text_size(s: Id, attrs: Id) -> CGSize {
    unsafe { msg![CGSize; s, "sizeWithAttributes:", attrs => Id] }
}

// ── Banner ──

// Layout in points (same proportions as the Windows banner).
const HEIGHT: f64 = 42.0;
const PAD_LEFT: f64 = 18.0;
const GAP_ICON: f64 = 8.0;
const GAP_SUB: f64 = 14.0;
const PAD_RIGHT: f64 = 20.0;
const TOP_MARGIN: f64 = 10.0;
const RADIUS: f64 = 10.0;
const ICON: &str = "\u{273B}"; // ✻

struct Ui {
    panel: Id,
    view: Id,
    bg: Id,
    a_icon: Id,
    a_title: Id,
    a_sub: Id,
    icon: Id,
    title: Id,
    sub: Id,
    s_icon: CGSize,
    s_title: CGSize,
    s_sub: CGSize,
    width: f64,
}

thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });

unsafe fn run(payload: &str) {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let app: Id = msg![Id; class("NSApplication\0"), "sharedApplication"];
        const ACCESSORY: isize = 1; // no Dock icon, never becomes the active app by itself
        msg![bool; app, "setActivationPolicy:", ACCESSORY => isize];

        let view_class = register_view_class();
        let f_icon: Id = msg![Id; class("NSFont\0"), "systemFontOfSize:", 17.0 => f64];
        let f_title: Id = msg![Id; class("NSFont\0"), "boldSystemFontOfSize:", 15.0 => f64];
        let f_sub: Id = msg![Id; class("NSFont\0"), "systemFontOfSize:", 12.0 => f64];
        let white = srgb(0xFF, 0xFF, 0xFF);
        let dim = srgb(0xFB, 0xE1, 0xD6);

        let rect = CGRect { origin: CGPoint::default(), size: CGSize { width: 300.0, height: HEIGHT } };
        const BORDERLESS: usize = 0;
        const NONACTIVATING_PANEL: usize = 1 << 7;
        const BACKING_BUFFERED: usize = 2;
        let panel: Id = msg![Id; class("NSPanel\0"), "alloc"];
        let panel: Id = msg![Id; panel, "initWithContentRect:styleMask:backing:defer:",
            rect => CGRect, BORDERLESS | NONACTIVATING_PANEL => usize, BACKING_BUFFERED => usize, false => bool];
        let clear: Id = msg![Id; class("NSColor\0"), "clearColor"];
        msg![(); panel, "setOpaque:", false => bool];
        msg![(); panel, "setBackgroundColor:", clear => Id];
        msg![(); panel, "setHasShadow:", true => bool];
        msg![(); panel, "setHidesOnDeactivate:", false => bool]; // we are never the active app
        msg![(); panel, "setReleasedWhenClosed:", false => bool];
        const STATUS_WINDOW_LEVEL: isize = 25;
        msg![(); panel, "setLevel:", STATUS_WINDOW_LEVEL => isize];
        const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
        const STATIONARY: usize = 1 << 4;
        const IGNORES_CYCLE: usize = 1 << 6;
        const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
        msg![(); panel, "setCollectionBehavior:", CAN_JOIN_ALL_SPACES | STATIONARY | IGNORES_CYCLE | FULL_SCREEN_AUXILIARY => usize];

        let view: Id = msg![Id; view_class, "alloc"];
        let view: Id = msg![Id; view, "initWithFrame:", rect => CGRect];
        msg![(); panel, "setContentView:", view => Id];

        let ui = Ui {
            panel,
            view,
            bg: srgb(0xD9, 0x77, 0x57),
            a_icon: attrs(f_icon, white),
            a_title: attrs(f_title, white),
            a_sub: attrs(f_sub, dim),
            icon: nsstring(ICON),
            title: std::ptr::null_mut(),
            sub: std::ptr::null_mut(),
            s_icon: CGSize::default(),
            s_title: CGSize::default(),
            s_sub: CGSize::default(),
            width: 0.0,
        };
        UI.with(|u| *u.borrow_mut() = Some(ui));
        update(payload);
        msg![(); panel, "orderFrontRegardless"];
        objc_autoreleasePoolPop(pool);

        msg![(); app, "run"];
    }
}

/// Sets the text, resizes, and moves the banner to the top center of the screen with the
/// mouse pointer (where the user is looking).
unsafe fn update(payload: &str) {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let (panel, view, width) = UI.with(|u| {
            let mut u = u.borrow_mut();
            let ui = u.as_mut().expect("banner not initialized");
            let (t, s) = payload.split_once('\n').unwrap_or((payload, ""));
            release(ui.title);
            release(ui.sub);
            ui.title = nsstring(t);
            ui.sub = nsstring(s);
            ui.s_icon = text_size(ui.icon, ui.a_icon);
            ui.s_title = text_size(ui.title, ui.a_title);
            ui.s_sub = if s.is_empty() { CGSize::default() } else { text_size(ui.sub, ui.a_sub) };
            let sub = if s.is_empty() { 0.0 } else { GAP_SUB + ui.s_sub.width };
            ui.width = (PAD_LEFT + ui.s_icon.width + GAP_ICON + ui.s_title.width + sub + PAD_RIGHT).ceil();
            (ui.panel, ui.view, ui.width)
        });

        let area = msg_rect(screen_with_mouse(), "visibleFrame\0");
        let frame = CGRect {
            origin: CGPoint {
                x: (area.origin.x + (area.size.width - width) / 2.0).round(),
                y: (area.origin.y + area.size.height - HEIGHT - TOP_MARGIN).round(),
            },
            size: CGSize { width, height: HEIGHT },
        };
        msg![(); panel, "setFrame:display:", frame => CGRect, true => bool];
        msg![(); view, "setNeedsDisplay:", true => bool];
        msg![(); panel, "display"];
        msg![(); panel, "invalidateShadow"]; // the shadow follows the drawn rounded shape
        objc_autoreleasePoolPop(pool);
    }
}

unsafe fn screen_with_mouse() -> Id {
    unsafe {
        let p: CGPoint = msg![CGPoint; class("NSEvent\0"), "mouseLocation"];
        let screens: Id = msg![Id; class("NSScreen\0"), "screens"];
        let n: usize = msg![usize; screens, "count"];
        for i in 0..n {
            let s: Id = msg![Id; screens, "objectAtIndex:", i => usize];
            let f = msg_rect(s, "frame\0");
            if p.x >= f.origin.x && p.x < f.origin.x + f.size.width && p.y >= f.origin.y && p.y < f.origin.y + f.size.height {
                return s;
            }
        }
        msg![Id; class("NSScreen\0"), "mainScreen"]
    }
}

/// An NSView subclass that draws the banner and closes it on click.
unsafe fn register_view_class() -> Id {
    unsafe {
        let cls = objc_allocateClassPair(class("NSView\0"), c"ClaudeStickyNotifyView".as_ptr(), 0);
        let rect_types = c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}";
        class_addMethod(cls, sel("drawRect:\0"), draw_rect as *const c_void, rect_types.as_ptr());
        class_addMethod(cls, sel("mouseDown:\0"), mouse_down as *const c_void, c"v@:@".as_ptr());
        class_addMethod(cls, sel("rightMouseDown:\0"), mouse_down as *const c_void, c"v@:@".as_ptr());
        // let the first click act even though our app is never active
        class_addMethod(cls, sel("acceptsFirstMouse:\0"), accepts_first_mouse as *const c_void, c"B@:@".as_ptr());
        objc_registerClassPair(cls);
        cls
    }
}

extern "C" fn mouse_down(_this: Id, _cmd: Sel, _event: Id) {
    quit();
}

extern "C" fn accepts_first_mouse(_this: Id, _cmd: Sel, _event: Id) -> bool {
    true
}

extern "C" fn draw_rect(_this: Id, _cmd: Sel, _dirty: CGRect) {
    UI.with(|u| {
        let u = u.borrow();
        let Some(ui) = u.as_ref() else { return };
        unsafe {
            let bounds = CGRect { origin: CGPoint::default(), size: CGSize { width: ui.width, height: HEIGHT } };
            msg![(); ui.bg, "set"];
            let path: Id = msg![Id; class("NSBezierPath\0"), "bezierPathWithRoundedRect:xRadius:yRadius:",
                bounds => CGRect, RADIUS => f64, RADIUS => f64];
            msg![(); path, "fill"];

            let draw = |s: Id, attrs: Id, size: CGSize, x: f64| {
                let p = CGPoint { x, y: ((HEIGHT - size.height) / 2.0).round() };
                msg![(); s, "drawAtPoint:withAttributes:", p => CGPoint, attrs => Id];
            };
            let mut x = PAD_LEFT;
            draw(ui.icon, ui.a_icon, ui.s_icon, x);
            x += ui.s_icon.width + GAP_ICON;
            draw(ui.title, ui.a_title, ui.s_title, x);
            x += ui.s_title.width + GAP_SUB;
            if ui.s_sub.width > 0.0 {
                draw(ui.sub, ui.a_sub, ui.s_sub, x);
            }
        }
    });
}
