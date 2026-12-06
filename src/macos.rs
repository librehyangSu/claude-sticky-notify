//! macOS: a native banner drawn with AppKit, called through the Objective-C runtime
//! (no dependencies, like the Win32 back end).
//!
//! The banner is a borderless, non-activating `NSPanel` at status-window level that joins
//! every Space and shows over full-screen apps, so it never takes focus. The process runs as
//! an accessory app (no Dock icon). Later hooks reach it through the socket in `unix.rs`.

use crate::items::{Item, Items, Msg};
use crate::unix;
use std::cell::RefCell;
use std::ffi::{c_char, c_void};

pub use crate::unix::{attach_console, os_prefers_korean};

pub fn show(item: Item) {
    let msg = Msg::Show(item);
    if !unix::send(&msg) {
        unix::spawn_detached(&msg.encode());
    }
}

/// `Some(id)` removes that session's item; `None` closes the banner.
pub fn dismiss(id: Option<String>) {
    unix::send(&Msg::Dismiss(id));
}

pub fn run_overlay(payload: &str) {
    let Some(msg) = Msg::decode(payload) else { return };
    if unix::send(&msg) {
        return; // a banner is already up and now has this item
    }
    // Normally this process becomes the banner that later hooks talk to. If another hook
    // started one at the same moment, hand the item over; if there is no usable socket at
    // all, show this item anyway (it just cannot be updated).
    if !unix::listen(on_message) && unix::send(&msg) {
        return;
    }
    let mut items = Items::default();
    if items.apply(msg) {
        unsafe { run(items) }
    }
}

/// Called on the socket thread: hand the message to the main (UI) thread.
fn on_message(msg: Msg) {
    let ctx = Box::into_raw(Box::new(msg));
    unsafe { dispatch_async_f((&raw const _dispatch_main_q).cast(), ctx.cast(), handle_message) }
}

extern "C" fn handle_message(ctx: *mut c_void) {
    let msg = unsafe { Box::from_raw(ctx.cast::<Msg>()) };
    let left = UI.with(|u| u.borrow_mut().as_mut().is_some_and(|ui| ui.items.apply(*msg)));
    refresh(left);
}

/// After the items changed: quit when none are left, otherwise lay out again.
fn refresh(any_left: bool) {
    if any_left {
        unsafe { relayout() }
    } else {
        quit()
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

unsafe fn srgb(color: crate::theme::Rgb) -> Id {
    let (r, g, b) = color.f();
    unsafe { retain(msg![Id; class("NSColor\0"), "colorWithSRGBRed:green:blue:alpha:", r => f64, g => f64, b => f64, 1.0 => f64]) }
}

/// System Settings > Appearance is Dark (or Auto, and it is dark now).
fn system_prefers_dark() -> bool {
    unsafe {
        let app: Id = msg![Id; class("NSApplication\0"), "sharedApplication"];
        let appearance: Id = msg![Id; app, "effectiveAppearance"];
        if appearance.is_null() {
            return false;
        }
        let name: Id = msg![Id; appearance, "name"];
        let s: *const c_char = if name.is_null() { std::ptr::null() } else { msg![*const c_char; name, "UTF8String"] };
        !s.is_null() && std::ffi::CStr::from_ptr(s).to_bytes().windows(4).any(|w| w == b"Dark")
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
const ROW_HEIGHT: f64 = 42.0;
const FOOTER_HEIGHT: f64 = 24.0;
const PAD_LEFT: f64 = 18.0;
const GAP_ICON: f64 = 8.0;
/// between the columns: title, project and session, hint
const GAP_SUB: f64 = 14.0;
const PAD_RIGHT: f64 = 20.0;
const TOP_MARGIN: f64 = 10.0;
const RADIUS: f64 = 10.0;
const ICON: &str = "\u{273B}"; // ✻

/// One visible row: a session's notification.
struct Row {
    title: Id,
    sub: Id,
    s_title: CGSize,
    s_sub: CGSize,
}

struct Ui {
    panel: Id,
    view: Id,
    bg: Id,
    border: Id,
    line: Id,
    a_icon: Id,
    a_title: Id,
    a_sub: Id,
    icon: Id,
    s_icon: CGSize,
    /// "dismiss", at the right end of every row
    hint: Id,
    s_hint: CGSize,
    /// where every row's sub starts, so subs line up in one column
    x_sub: f64,
    items: Items,
    rows: Vec<Row>,
    /// "+N" when more items than rows (null otherwise)
    more: Id,
    s_more: CGSize,
    width: f64,
    height: f64,
    /// Saved position (fractions of the work area), None for top center.
    pos: Option<(f64, f64)>,
    /// Dragged during this banner's life: stay on the screen it was dragged to.
    dragged: bool,
    drag: Option<Drag>,
}

/// A press on the banner: becomes a drag once the pointer moves far enough.
struct Drag {
    start: CGPoint,
    origin: CGPoint,
    moving: bool,
}

thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });

unsafe fn run(items: Items) {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let app: Id = msg![Id; class("NSApplication\0"), "sharedApplication"];
        const ACCESSORY: isize = 1; // no Dock icon, never becomes the active app by itself
        msg![bool; app, "setActivationPolicy:", ACCESSORY => isize];

        let view_class = register_view_class();
        let f_icon: Id = msg![Id; class("NSFont\0"), "systemFontOfSize:", 17.0 => f64];
        let f_title: Id = msg![Id; class("NSFont\0"), "boldSystemFontOfSize:", 15.0 => f64];
        let f_sub: Id = msg![Id; class("NSFont\0"), "systemFontOfSize:", 12.0 => f64];
        let pal = crate::theme::palette(system_prefers_dark);

        let rect = CGRect { origin: CGPoint::default(), size: CGSize { width: 300.0, height: ROW_HEIGHT } };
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

        let icon = nsstring(ICON);
        let a_icon = attrs(f_icon, srgb(pal.icon));
        let a_sub = attrs(f_sub, srgb(pal.fg_dim));
        let hint = nsstring(crate::texts().hint);
        let ui = Ui {
            panel,
            view,
            bg: srgb(pal.bg),
            border: srgb(pal.border),
            line: srgb(pal.line),
            a_icon,
            a_title: attrs(f_title, srgb(pal.fg)),
            a_sub,
            icon,
            s_icon: text_size(icon, a_icon),
            hint,
            s_hint: text_size(hint, a_sub),
            x_sub: 0.0,
            items,
            rows: Vec::new(),
            more: std::ptr::null_mut(),
            s_more: CGSize::default(),
            width: 0.0,
            height: 0.0,
            pos: crate::config::position(),
            dragged: false,
            drag: None,
        };
        UI.with(|u| *u.borrow_mut() = Some(ui));
        relayout();
        msg![(); panel, "setAlphaValue:", crate::config::opacity() => f64];
        msg![(); panel, "orderFrontRegardless"];
        objc_autoreleasePoolPop(pool);

        msg![(); app, "run"];
    }
}

/// Rebuilds the rows from the items (newest first), resizes, and places the banner on the screen
/// with the mouse pointer (or the one it was dragged to): top center, or the saved position.
unsafe fn relayout() {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let (panel, view, width, height, pos, dragged) = UI.with(|u| {
            let mut u = u.borrow_mut();
            let ui = u.as_mut().expect("banner not initialized");
            for row in ui.rows.drain(..) {
                release(row.title);
                release(row.sub);
            }
            release(ui.more);
            let (mut max_title, mut max_sub) = (0.0f64, 0.0f64);
            for item in ui.items.visible() {
                let title = nsstring(&item.title);
                let sub = nsstring(&item.sub);
                let s_title = text_size(title, ui.a_title);
                let s_sub = if item.sub.is_empty() { CGSize::default() } else { text_size(sub, ui.a_sub) };
                max_title = max_title.max(s_title.width);
                max_sub = max_sub.max(s_sub.width);
                ui.rows.push(Row { title, sub, s_title, s_sub });
            }
            // three columns: icon and title, project and session, hint
            ui.x_sub = PAD_LEFT + ui.s_icon.width + GAP_ICON + max_title + GAP_SUB;
            let sub_w = if max_sub > 0.0 { GAP_SUB + max_sub } else { 0.0 };
            let width = PAD_LEFT + ui.s_icon.width + GAP_ICON + max_title + sub_w + GAP_SUB + ui.s_hint.width + PAD_RIGHT;
            match ui.items.more_label() {
                Some(label) => {
                    ui.more = nsstring(&label);
                    ui.s_more = text_size(ui.more, ui.a_sub);
                }
                None => ui.more = std::ptr::null_mut(),
            }
            ui.width = width.ceil();
            ui.height = ROW_HEIGHT * ui.rows.len() as f64 + if ui.more.is_null() { 0.0 } else { FOOTER_HEIGHT };
            (ui.panel, ui.view, ui.width, ui.height, ui.pos, ui.dragged)
        });

        let area = work_area(if dragged { panel_screen(panel) } else { screen_with_mouse() });
        // place() counts down from the top of the work area; AppKit counts up from the bottom
        let (x, from_top) = crate::place::place(top_down(area), width, height, pos, TOP_MARGIN);
        let frame = CGRect { origin: CGPoint { x, y: area.origin.y + area.size.height - from_top - height }, size: CGSize { width, height } };
        msg![(); panel, "setFrame:display:", frame => CGRect, true => bool];
        msg![(); view, "setNeedsDisplay:", true => bool];
        msg![(); panel, "display"];
        msg![(); panel, "invalidateShadow"]; // the shadow follows the drawn rounded shape
        objc_autoreleasePoolPop(pool);
    }
}

unsafe fn work_area(screen: Id) -> CGRect {
    unsafe { msg_rect(screen, "visibleFrame\0") }
}

/// The work area with y measured down from its top edge, as place() expects.
fn top_down(area: CGRect) -> crate::place::Rect {
    crate::place::Rect { x: area.origin.x, y: 0.0, w: area.size.width, h: area.size.height }
}

/// The screen the banner is on, or the one with the mouse pointer.
unsafe fn panel_screen(panel: Id) -> Id {
    unsafe {
        let s: Id = msg![Id; panel, "screen"];
        if s.is_null() { screen_with_mouse() } else { s }
    }
}

/// Saves where the banner was dropped, relative to the work area of its screen.
unsafe fn save_position(panel: Id) {
    unsafe {
        let f = msg_rect(panel, "frame\0");
        let area = work_area(panel_screen(panel));
        let from_top = area.origin.y + area.size.height - (f.origin.y + f.size.height);
        let (fx, fy) = crate::place::fractions(top_down(area), f.origin.x, from_top, f.size.width);
        crate::config::save_position(fx, fy);
        UI.with(|u| {
            if let Some(ui) = u.borrow_mut().as_mut() {
                ui.pos = Some((fx, fy));
                ui.dragged = true;
            }
        });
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

/// An NSView subclass that draws the banner and handles clicks.
unsafe fn register_view_class() -> Id {
    unsafe {
        let cls = objc_allocateClassPair(class("NSView\0"), c"ClaudeStickyNotifyView".as_ptr(), 0);
        let rect_types = c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}";
        class_addMethod(cls, sel("drawRect:\0"), draw_rect as *const c_void, rect_types.as_ptr());
        class_addMethod(cls, sel("mouseDown:\0"), mouse_down as *const c_void, c"v@:@".as_ptr());
        class_addMethod(cls, sel("mouseDragged:\0"), mouse_dragged as *const c_void, c"v@:@".as_ptr());
        class_addMethod(cls, sel("mouseUp:\0"), mouse_up as *const c_void, c"v@:@".as_ptr());
        class_addMethod(cls, sel("rightMouseDown:\0"), right_mouse_down as *const c_void, c"v@:@".as_ptr());
        // let the first click act even though our app is never active
        class_addMethod(cls, sel("acceptsFirstMouse:\0"), accepts_first_mouse as *const c_void, c"B@:@".as_ptr());
        objc_registerClassPair(cls);
        cls
    }
}

/// A press may become a drag (move the banner) or stay a click.
extern "C" fn mouse_down(_this: Id, _cmd: Sel, _event: Id) {
    unsafe {
        let start: CGPoint = msg![CGPoint; class("NSEvent\0"), "mouseLocation"];
        UI.with(|u| {
            if let Some(ui) = u.borrow_mut().as_mut() {
                let origin = msg_rect(ui.panel, "frame\0").origin;
                ui.drag = Some(Drag { start, origin, moving: false });
            }
        });
    }
}

extern "C" fn mouse_dragged(_this: Id, _cmd: Sel, _event: Id) {
    unsafe {
        let p: CGPoint = msg![CGPoint; class("NSEvent\0"), "mouseLocation"];
        let to = UI.with(|u| {
            let mut u = u.borrow_mut();
            let ui = u.as_mut()?;
            let d = ui.drag.as_mut()?;
            let (dx, dy) = (p.x - d.start.x, p.y - d.start.y);
            d.moving = d.moving || crate::place::is_drag(dx, dy, 1.0); // points, already scaled
            d.moving.then_some((ui.panel, CGPoint { x: d.origin.x + dx, y: d.origin.y + dy }))
        });
        if let Some((panel, origin)) = to {
            msg![(); panel, "setFrameOrigin:", origin => CGPoint];
        }
    }
}

/// After a drag: remember the place. After a click: remove that row's item (the "+N" line
/// does nothing).
extern "C" fn mouse_up(_this: Id, _cmd: Sel, event: Id) {
    let drag = UI.with(|u| u.borrow_mut().as_mut().and_then(|ui| ui.drag.take()));
    if let Some(Drag { moving: true, .. }) = drag {
        unsafe {
            let panel = UI.with(|u| u.borrow().as_ref().map(|ui| ui.panel));
            if let Some(panel) = panel {
                save_position(panel);
                relayout(); // keeps it inside the screen
            }
        }
        return;
    }
    // window coordinates start at the bottom left; rows are counted from the top
    let p: CGPoint = unsafe { msg![CGPoint; event, "locationInWindow"] };
    let left = UI.with(|u| {
        let mut u = u.borrow_mut();
        let Some(ui) = u.as_mut() else { return false };
        let row = ((ui.height - p.y) / ROW_HEIGHT).floor().max(0.0) as usize;
        ui.items.remove_row(row)
    });
    refresh(left);
}

/// Right-click clears everything.
extern "C" fn right_mouse_down(_this: Id, _cmd: Sel, _event: Id) {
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
            let bounds = CGRect { origin: CGPoint::default(), size: CGSize { width: ui.width, height: ui.height } };
            // the outline, then the background one point inside it
            let rounded = |color: Id, inset: f64| {
                let r = CGRect {
                    origin: CGPoint { x: inset, y: inset },
                    size: CGSize { width: bounds.size.width - 2.0 * inset, height: bounds.size.height - 2.0 * inset },
                };
                msg![(); color, "set"];
                let path: Id = msg![Id; class("NSBezierPath\0"), "bezierPathWithRoundedRect:xRadius:yRadius:",
                    r => CGRect, RADIUS - inset => f64, RADIUS - inset => f64];
                msg![(); path, "fill"];
            };
            rounded(ui.border, 0.0);
            rounded(ui.bg, 1.0);

            // (x, bottom of the band, band height)
            let draw = |s: Id, attrs: Id, size: CGSize, x: f64, y0: f64, band: f64| {
                let p = CGPoint { x, y: (y0 + (band - size.height) / 2.0).round() };
                msg![(); s, "drawAtPoint:withAttributes:", p => CGPoint, attrs => Id];
            };
            let divider = |y: f64| {
                msg![(); ui.line, "set"];
                let r = CGRect { origin: CGPoint { x: 14.0, y }, size: CGSize { width: ui.width - 28.0, height: 1.0 } };
                msg![(); class("NSBezierPath\0"), "fillRect:", r => CGRect];
            };
            let text_x = PAD_LEFT + ui.s_icon.width + GAP_ICON;
            for (i, row) in ui.rows.iter().enumerate() {
                let top = ui.height - ROW_HEIGHT * i as f64;
                let y0 = top - ROW_HEIGHT;
                if i > 0 {
                    divider(top - 1.0);
                }
                draw(ui.icon, ui.a_icon, ui.s_icon, PAD_LEFT, y0, ROW_HEIGHT);
                draw(row.title, ui.a_title, row.s_title, text_x, y0, ROW_HEIGHT);
                if row.s_sub.width > 0.0 {
                    draw(row.sub, ui.a_sub, row.s_sub, ui.x_sub, y0, ROW_HEIGHT);
                }
                draw(ui.hint, ui.a_sub, ui.s_hint, ui.width - PAD_RIGHT - ui.s_hint.width, y0, ROW_HEIGHT);
            }
            if !ui.more.is_null() {
                divider(FOOTER_HEIGHT - 1.0);
                draw(ui.more, ui.a_sub, ui.s_more, text_x, 0.0, FOOTER_HEIGHT);
            }
        }
    });
}
