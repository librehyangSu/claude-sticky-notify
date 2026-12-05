//! Linux: a native banner drawn with Xlib and cairo/pango.
//!
//! Wayland does not let ordinary windows choose their position or stay on top (GNOME has
//! no layer-shell), so the banner is an X11 window: it works on X11 sessions and, through
//! XWayland, on GNOME and KDE Wayland sessions. It is override-redirect (the window manager
//! never focuses or decorates it) and re-raised every few seconds, like the Windows banner.
//!
//! Every library is loaded at run time with `dlopen`, so the binary has no build-time or hard
//! run-time dependencies. Without them, or without an X server, the banner falls back to
//! the desktop's notifications (`notify-send`, then `zenity`).

use crate::items::{Item, Items, MAX_ROWS, Msg};
use crate::unix;
use std::ffi::{CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};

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
    let Some(mut banner) = (unsafe { Banner::open() }) else {
        if let Msg::Show(item) = msg {
            notify(&item);
        }
        return;
    };
    let Some(listener) = unix::bind() else {
        unix::send(&msg); // another hook started a banner at the same moment
        return;
    };
    if banner.items.apply(msg) {
        unsafe { banner.run(listener) }
    }
}

/// Fallback: critical notifications stay until dismissed on most desktops. Without a
/// notification daemon (WSLg, some window managers) notify-send fails; then use zenity.
fn notify(item: &Item) {
    let quiet = |c: &mut Command| {
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    };
    let mut n = Command::new("notify-send");
    n.args(["-u", "critical", "-a", "Claude Code", &item.title, &item.sub]);
    quiet(&mut n);
    if !n.status().is_ok_and(|s| s.success()) {
        let mut z = Command::new("zenity");
        z.args(["--info", "--title=Claude Code", &format!("--text={}\n{}", item.title, item.sub)]);
        quiet(&mut z);
        let _ = z.status();
    }
}

fn quit() -> ! {
    unix::cleanup();
    std::process::exit(0)
}

// ── run-time linking ──

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn poll(fds: *mut PollFd, n: c_ulong, timeout_ms: c_int) -> c_int;
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}
const POLLIN: i16 = 0x1;
const POLLERR: i16 = 0x8;
const POLLHUP: i16 = 0x10;

/// A struct of function pointers filled from a shared library with dlsym.
macro_rules! dylib {
    ($name:ident [$($file:literal),+] { $(fn $f:ident($($a:ty),*) $(-> $r:ty)?;)* }) => {
        #[allow(non_snake_case)]
        struct $name { $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl $name {
            unsafe fn load() -> Option<Self> {
                const RTLD_NOW: c_int = 2;
                unsafe {
                    let h = [$($file),+].iter().map(|f| dlopen(f.as_ptr().cast(), RTLD_NOW)).find(|h| !h.is_null())?;
                    Some(Self { $($f: {
                        let p = dlsym(h, concat!(stringify!($f), "\0").as_ptr().cast());
                        if p.is_null() { return None; }
                        std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($a),*) $(-> $r)?>(p)
                    },)* })
                }
            }
        }
    };
}

type Display = *mut c_void;
type Window = c_ulong;
type Atom = c_ulong;
type Ptr = *mut c_void;

#[repr(C)]
struct XVisualInfo {
    visual: Ptr,
    visualid: c_ulong,
    screen: c_int,
    depth: c_int,
    class: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    colormap_size: c_int,
    bits_per_rgb: c_int,
}

#[repr(C)]
struct XSetWindowAttributes {
    background_pixmap: c_ulong,
    background_pixel: c_ulong,
    border_pixmap: c_ulong,
    border_pixel: c_ulong,
    bit_gravity: c_int,
    win_gravity: c_int,
    backing_store: c_int,
    backing_planes: c_ulong,
    backing_pixel: c_ulong,
    save_under: c_int,
    event_mask: c_long,
    do_not_propagate_mask: c_long,
    override_redirect: c_int,
    colormap: c_ulong,
    cursor: c_ulong,
}

#[repr(C)]
struct XRRMonitorInfo {
    name: Atom,
    primary: c_int,
    automatic: c_int,
    noutput: c_int,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    mwidth: c_int,
    mheight: c_int,
    outputs: *mut c_ulong,
}

#[repr(C)]
struct XRectangle {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

/// XEvent is a 24-long union; only the type and a button event's y and button are read.
#[repr(C)]
struct XEvent([c_long; 24]);
impl XEvent {
    fn kind(&self) -> c_int {
        self.0[0] as c_int
    }
    /// XButtonEvent.y (offset 68 on LP64), relative to the window
    fn y(&self) -> c_int {
        unsafe { *(self.0.as_ptr().cast::<u8>().add(68).cast::<c_int>()) }
    }
    /// XButtonEvent.time (offset 56 on LP64)
    fn time(&self) -> c_ulong {
        self.0[7] as c_ulong
    }
    /// XButtonEvent.button (offset 84 on LP64)
    fn button(&self) -> c_uint {
        unsafe { *(self.0.as_ptr().cast::<u8>().add(84).cast::<c_uint>()) }
    }
}

dylib!(X11 ["libX11.so.6\0", "libX11.so\0"] {
    fn XOpenDisplay(*const c_char) -> Display;
    fn XDefaultScreen(Display) -> c_int;
    fn XRootWindow(Display, c_int) -> Window;
    fn XDefaultVisual(Display, c_int) -> Ptr;
    fn XDefaultDepth(Display, c_int) -> c_int;
    fn XDefaultColormap(Display, c_int) -> c_ulong;
    fn XDisplayWidth(Display, c_int) -> c_int;
    fn XDisplayHeight(Display, c_int) -> c_int;
    fn XMatchVisualInfo(Display, c_int, c_int, c_int, *mut XVisualInfo) -> c_int;
    fn XCreateColormap(Display, Window, Ptr, c_int) -> c_ulong;
    fn XCreateWindow(Display, Window, c_int, c_int, c_uint, c_uint, c_uint, c_int, c_uint, Ptr, c_ulong, *mut XSetWindowAttributes) -> Window;
    fn XInternAtom(Display, *const c_char, c_int) -> Atom;
    fn XChangeProperty(Display, Window, Atom, Atom, c_int, c_int, *const u8, c_int) -> c_int;
    fn XGetWindowProperty(Display, Window, Atom, c_long, c_long, c_int, Atom, *mut Atom, *mut c_int, *mut c_ulong, *mut c_ulong, *mut *mut u8) -> c_int;
    fn XGetSelectionOwner(Display, Atom) -> Window;
    fn XGetDefault(Display, *const c_char, *const c_char) -> *const c_char;
    fn XStoreName(Display, Window, *const c_char) -> c_int;
    fn XCreateFontCursor(Display, c_uint) -> c_ulong;
    fn XMapRaised(Display, Window) -> c_int;
    fn XRaiseWindow(Display, Window) -> c_int;
    fn XMoveResizeWindow(Display, Window, c_int, c_int, c_uint, c_uint) -> c_int;
    fn XQueryPointer(Display, Window, *mut Window, *mut Window, *mut c_int, *mut c_int, *mut c_int, *mut c_int, *mut c_uint) -> c_int;
    fn XPending(Display) -> c_int;
    fn XNextEvent(Display, *mut XEvent) -> c_int;
    fn XConnectionNumber(Display) -> c_int;
    fn XFlush(Display) -> c_int;
    fn XSendEvent(Display, Window, c_int, c_long, *mut XEvent) -> c_int;
    fn XFree(Ptr) -> c_int;
});

dylib!(Xrandr ["libXrandr.so.2\0", "libXrandr.so\0"] {
    fn XRRGetMonitors(Display, Window, c_int, *mut c_int) -> *mut XRRMonitorInfo;
    fn XRRFreeMonitors(*mut XRRMonitorInfo);
});

dylib!(Xext ["libXext.so.6\0", "libXext.so\0"] {
    fn XShapeCombineRectangles(Display, Window, c_int, c_int, c_int, *const XRectangle, c_int, c_int, c_int);
});

dylib!(Cairo ["libcairo.so.2\0", "libcairo.so\0"] {
    fn cairo_xlib_surface_create(Display, Window, Ptr, c_int, c_int) -> Ptr;
    fn cairo_xlib_surface_set_size(Ptr, c_int, c_int);
    fn cairo_image_surface_create(c_int, c_int, c_int) -> Ptr;
    fn cairo_surface_flush(Ptr);
    fn cairo_create(Ptr) -> Ptr;
    fn cairo_destroy(Ptr);
    fn cairo_set_operator(Ptr, c_int);
    fn cairo_set_source_rgba(Ptr, f64, f64, f64, f64);
    fn cairo_paint(Ptr);
    fn cairo_new_sub_path(Ptr);
    fn cairo_arc(Ptr, f64, f64, f64, f64, f64);
    fn cairo_close_path(Ptr);
    fn cairo_fill(Ptr);
    fn cairo_move_to(Ptr, f64, f64);
    fn cairo_rectangle(Ptr, f64, f64, f64, f64);
});

dylib!(Pango ["libpango-1.0.so.0\0", "libpango-1.0.so\0"] {
    fn pango_font_description_from_string(*const c_char) -> Ptr;
    fn pango_font_description_set_absolute_size(Ptr, f64);
    fn pango_layout_set_font_description(Ptr, Ptr);
    fn pango_layout_set_text(Ptr, *const c_char, c_int);
    fn pango_layout_get_pixel_size(Ptr, *mut c_int, *mut c_int);
});

dylib!(PangoCairo ["libpangocairo-1.0.so.0\0", "libpangocairo-1.0.so\0"] {
    fn pango_cairo_create_layout(Ptr) -> Ptr;
    fn pango_cairo_update_layout(Ptr, Ptr);
    fn pango_cairo_show_layout(Ptr, Ptr);
});

// ── banner ──

const BG: (f64, f64, f64) = (0xD9 as f64 / 255.0, 0x77 as f64 / 255.0, 0x57 as f64 / 255.0);
const FG: (f64, f64, f64) = (1.0, 1.0, 1.0);
const FG_DIM: (f64, f64, f64) = (0xFB as f64 / 255.0, 0xE1 as f64 / 255.0, 0xD6 as f64 / 255.0);
const LINE: (f64, f64, f64) = (0xE6 as f64 / 255.0, 0x95 as f64 / 255.0, 0x7B as f64 / 255.0);
const ROW_HEIGHT: f64 = 42.0;
const FOOTER_HEIGHT: f64 = 24.0;
const ICON: &str = "\u{273B}"; // ✻
const RAISE_EVERY_MS: c_int = 3000;

/// Inset of each pixel row for a rounded rectangle, used to shape the window when there is
/// no compositor to blend transparent corners.
fn corner_insets(h: i32, r: i32) -> Vec<i32> {
    (0..h)
        .map(|y| {
            let dy = if y < r {
                r as f64 - y as f64 - 0.5
            } else if y >= h - r {
                (y - (h - r)) as f64 + 0.5
            } else {
                return 0;
            };
            let rf = r as f64;
            (rf - (rf * rf - dy * dy).max(0.0).sqrt()).round() as i32
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Text {
    layout: Ptr,
    w: c_int,
    h: c_int,
}

struct Banner {
    x: X11,
    xrandr: Option<Xrandr>,
    xext: Option<Xext>,
    cairo: Cairo,
    pc: PangoCairo,
    pango: Pango,
    dpy: Display,
    screen: c_int,
    root: Window,
    win: Window,
    surface: Ptr,
    argb: bool,
    scale: f64,
    icon: Text,
    /// title and subtitle layouts, one pair per row
    rows: Vec<(Text, Text)>,
    /// "+N" when more items than rows
    more: Text,
    items: Items,
    shown: usize,
    has_more: bool,
    row_h: i32,
    w: i32,
    h: i32,
}

impl Banner {
    /// Loads the libraries, connects to the X server and creates the (unmapped) window.
    unsafe fn open() -> Option<Self> {
        unsafe {
            let x = X11::load()?;
            let cairo = Cairo::load()?;
            let pango = Pango::load()?;
            let pc = PangoCairo::load()?;
            let dpy = (x.XOpenDisplay)(null());
            if dpy.is_null() {
                return None;
            }
            let screen = (x.XDefaultScreen)(dpy);
            let root = (x.XRootWindow)(dpy, screen);
            let atom = |name: &str| {
                let c = CString::new(name).unwrap_or_default();
                (x.XInternAtom)(dpy, c.as_ptr(), 0)
            };

            // Transparent rounded corners need a compositor; otherwise the window is shaped.
            let composited = (x.XGetSelectionOwner)(dpy, atom(&format!("_NET_WM_CM_S{screen}"))) != 0;
            let mut vi: XVisualInfo = std::mem::zeroed();
            const TRUE_COLOR: c_int = 4;
            let argb = composited && (x.XMatchVisualInfo)(dpy, screen, 32, TRUE_COLOR, &mut vi) != 0;
            let (visual, depth, colormap) = if argb {
                (vi.visual, 32, (x.XCreateColormap)(dpy, root, vi.visual, 0))
            } else {
                ((x.XDefaultVisual)(dpy, screen), (x.XDefaultDepth)(dpy, screen), (x.XDefaultColormap)(dpy, screen))
            };

            const EXPOSURE: c_long = 1 << 15;
            const BUTTON_PRESS: c_long = 1 << 2;
            const BUTTON_RELEASE: c_long = 1 << 3;
            const XC_HAND2: c_uint = 60;
            let mut attrs: XSetWindowAttributes = std::mem::zeroed();
            attrs.background_pixel = if argb { 0 } else { 0xD97757 };
            attrs.border_pixel = 0;
            attrs.override_redirect = 1; // no focus, no decorations, our own position
            attrs.event_mask = EXPOSURE | BUTTON_PRESS | BUTTON_RELEASE;
            attrs.colormap = colormap;
            attrs.cursor = (x.XCreateFontCursor)(dpy, XC_HAND2);
            const CW_BACK_PIXEL: c_ulong = 1 << 1;
            const CW_BORDER_PIXEL: c_ulong = 1 << 3;
            const CW_OVERRIDE_REDIRECT: c_ulong = 1 << 9;
            const CW_EVENT_MASK: c_ulong = 1 << 11;
            const CW_COLORMAP: c_ulong = 1 << 13;
            const CW_CURSOR: c_ulong = 1 << 14;
            let mask = CW_BACK_PIXEL | CW_BORDER_PIXEL | CW_OVERRIDE_REDIRECT | CW_EVENT_MASK | CW_COLORMAP | CW_CURSOR;
            const INPUT_OUTPUT: c_uint = 1;
            let win = (x.XCreateWindow)(dpy, root, 0, 0, 1, 1, 0, depth, INPUT_OUTPUT, visual, mask, &mut attrs);
            if win == 0 {
                return None;
            }
            (x.XStoreName)(dpy, win, c"Claude Code".as_ptr());
            // a hint for compositors (effects, shadows); override-redirect already does the rest
            const XA_ATOM: Atom = 4;
            let notification = atom("_NET_WM_WINDOW_TYPE_NOTIFICATION");
            (x.XChangeProperty)(dpy, win, atom("_NET_WM_WINDOW_TYPE"), XA_ATOM, 32, 0, (&raw const notification).cast(), 1);

            let surface = (cairo.cairo_xlib_surface_create)(dpy, win, visual, 1, 1);

            // Xft.dpi is how desktops pass the scale factor to X11 apps
            let dpi = (x.XGetDefault)(dpy, c"Xft".as_ptr(), c"dpi".as_ptr());
            let scale = if dpi.is_null() { None } else { std::ffi::CStr::from_ptr(dpi).to_str().ok().and_then(|s| s.trim().parse::<f64>().ok()) };
            let scale = scale.map_or(1.0, |d| (d / 96.0).clamp(1.0, 4.0));

            // layouts are created once on a scratch context and re-targeted when drawing
            const FORMAT_ARGB32: c_int = 0;
            let scratch = (cairo.cairo_create)((cairo.cairo_image_surface_create)(FORMAT_ARGB32, 1, 1));
            let text = |font: &std::ffi::CStr, px: f64| {
                let layout = (pc.pango_cairo_create_layout)(scratch);
                let desc = (pango.pango_font_description_from_string)(font.as_ptr());
                (pango.pango_font_description_set_absolute_size)(desc, px * scale * 1024.0); // PANGO_SCALE
                (pango.pango_layout_set_font_description)(layout, desc);
                Text { layout, w: 0, h: 0 }
            };
            let icon = text(c"Sans", 17.0);
            let rows = (0..MAX_ROWS).map(|_| (text(c"Sans Bold", 15.0), text(c"Sans", 12.0))).collect();
            let more = text(c"Sans", 12.0);

            Some(Banner {
                xrandr: Xrandr::load(),
                xext: Xext::load(),
                x,
                cairo,
                pc,
                pango,
                dpy,
                screen,
                root,
                win,
                surface,
                argb,
                scale,
                icon,
                rows,
                more,
                items: Items::default(),
                shown: 0,
                has_more: false,
                row_h: 0,
                w: 0,
                h: 0,
            })
        }
    }

    fn sc(&self, v: f64) -> i32 {
        (v * self.scale).round() as i32
    }

    unsafe fn set_text(&self, t: &mut Text, s: &str) {
        unsafe {
            (self.pango.pango_layout_set_text)(t.layout, s.as_ptr().cast(), s.len() as c_int);
            (self.pango.pango_layout_get_pixel_size)(t.layout, &mut t.w, &mut t.h);
        }
    }

    /// Lays the items out as rows (newest first), resizes, and moves the banner to the top
    /// center of the monitor with the mouse pointer.
    unsafe fn relayout(&mut self) {
        unsafe {
            let mut icon = self.icon;
            self.set_text(&mut icon, ICON);
            self.icon = icon;
            let text_x = self.sc(18.0) + self.icon.w + self.sc(8.0);
            let mut rows = std::mem::take(&mut self.rows);
            let mut w = 0;
            for (item, (title, sub)) in self.items.visible().iter().zip(rows.iter_mut()) {
                self.set_text(title, &item.title);
                self.set_text(sub, &item.sub);
                if item.sub.is_empty() {
                    sub.w = 0;
                }
                let sub_w = if sub.w > 0 { self.sc(14.0) + sub.w } else { 0 };
                w = w.max(text_x + title.w + sub_w + self.sc(20.0));
            }
            self.rows = rows;
            self.shown = self.items.visible().len();
            let label = self.items.more_label();
            self.has_more = label.is_some();
            let mut more = self.more;
            self.set_text(&mut more, label.as_deref().unwrap_or(""));
            self.more = more;

            self.row_h = self.sc(ROW_HEIGHT);
            self.w = w;
            self.h = self.row_h * self.shown as i32 + if self.has_more { self.sc(FOOTER_HEIGHT) } else { 0 };

            let (mx, my, mw, mh) = self.monitor_with_pointer();
            let top = self.work_area_top(my, mh);
            let x = mx + (mw - self.w) / 2;
            let y = top + self.sc(10.0);
            (self.x.XMoveResizeWindow)(self.dpy, self.win, x, y, self.w as c_uint, self.h as c_uint);
            (self.cairo.cairo_xlib_surface_set_size)(self.surface, self.w, self.h);
            if !self.argb {
                self.shape();
            }
            (self.x.XRaiseWindow)(self.dpy, self.win);
            self.draw();
        }
    }

    /// After the items changed: quit when none are left, otherwise lay out again.
    unsafe fn refresh(&mut self, any_left: bool) {
        if !any_left {
            quit();
        }
        unsafe { self.relayout() }
    }

    unsafe fn monitor_with_pointer(&self) -> (i32, i32, i32, i32) {
        unsafe {
            let (mut r, mut c, mut px, mut py, mut wx, mut wy, mut m) = (0, 0, 0, 0, 0, 0, 0);
            (self.x.XQueryPointer)(self.dpy, self.root, &mut r, &mut c, &mut px, &mut py, &mut wx, &mut wy, &mut m);
            if let Some(xr) = &self.xrandr {
                let mut n = 0;
                let list = (xr.XRRGetMonitors)(self.dpy, self.root, 1, &mut n);
                if !list.is_null() && n > 0 {
                    let ms = std::slice::from_raw_parts(list, n as usize);
                    let pick = ms
                        .iter()
                        .find(|m| px >= m.x && px < m.x + m.width && py >= m.y && py < m.y + m.height)
                        .or_else(|| ms.iter().find(|m| m.primary != 0))
                        .unwrap_or(&ms[0]);
                    let r = (pick.x, pick.y, pick.width, pick.height);
                    (xr.XRRFreeMonitors)(list);
                    return r;
                }
            }
            (0, 0, (self.x.XDisplayWidth)(self.dpy, self.screen), (self.x.XDisplayHeight)(self.dpy, self.screen))
        }
    }

    /// Top of the usable area (below a top panel), from _NET_WORKAREA when it applies.
    unsafe fn work_area_top(&self, my: i32, mh: i32) -> i32 {
        unsafe {
            let name = c"_NET_WORKAREA";
            let prop = (self.x.XInternAtom)(self.dpy, name.as_ptr(), 1);
            if prop == 0 {
                return my;
            }
            const XA_CARDINAL: Atom = 6;
            let (mut ty, mut fmt, mut n, mut after, mut data) = (0, 0, 0, 0, null_mut());
            let ok = (self.x.XGetWindowProperty)(self.dpy, self.root, prop, 0, 4, 0, XA_CARDINAL, &mut ty, &mut fmt, &mut n, &mut after, &mut data) == 0;
            let mut top = my;
            if ok && !data.is_null() {
                if fmt == 32 && n >= 4 {
                    let wy = *data.cast::<c_long>().add(1) as i32;
                    if wy > my && wy < my + mh / 2 {
                        top = wy;
                    }
                }
                (self.x.XFree)(data.cast());
            }
            top
        }
    }

    unsafe fn shape(&self) {
        let Some(xext) = &self.xext else { return };
        let rects: Vec<XRectangle> = corner_insets(self.h, self.sc(10.0))
            .iter()
            .enumerate()
            .map(|(y, &inset)| XRectangle { x: inset as i16, y: y as i16, width: (self.w - 2 * inset).max(0) as u16, height: 1 })
            .collect();
        const SHAPE_BOUNDING: c_int = 0;
        const SHAPE_SET: c_int = 0;
        const YX_BANDED: c_int = 3;
        unsafe { (xext.XShapeCombineRectangles)(self.dpy, self.win, SHAPE_BOUNDING, 0, 0, rects.as_ptr(), rects.len() as c_int, SHAPE_SET, YX_BANDED) }
    }

    unsafe fn draw(&self) {
        unsafe {
            let c = &self.cairo;
            let cr = (c.cairo_create)(self.surface);
            if self.argb {
                const SOURCE: c_int = 1;
                const OVER: c_int = 2;
                (c.cairo_set_operator)(cr, SOURCE);
                (c.cairo_set_source_rgba)(cr, 0.0, 0.0, 0.0, 0.0);
                (c.cairo_paint)(cr);
                (c.cairo_set_operator)(cr, OVER);
            }
            let (w, h, r) = (self.w as f64, self.h as f64, self.sc(10.0) as f64);
            let deg = std::f64::consts::PI / 180.0;
            (c.cairo_new_sub_path)(cr);
            (c.cairo_arc)(cr, w - r, r, r, -90.0 * deg, 0.0);
            (c.cairo_arc)(cr, w - r, h - r, r, 0.0, 90.0 * deg);
            (c.cairo_arc)(cr, r, h - r, r, 90.0 * deg, 180.0 * deg);
            (c.cairo_arc)(cr, r, r, r, 180.0 * deg, 270.0 * deg);
            (c.cairo_close_path)(cr);
            (c.cairo_set_source_rgba)(cr, BG.0, BG.1, BG.2, 1.0);
            (c.cairo_fill)(cr);

            let put = |t: &Text, color: (f64, f64, f64), x: i32, y0: i32, band: i32| {
                (c.cairo_move_to)(cr, x as f64, (y0 + (band - t.h) / 2) as f64);
                (c.cairo_set_source_rgba)(cr, color.0, color.1, color.2, 1.0);
                (self.pc.pango_cairo_update_layout)(cr, t.layout);
                (self.pc.pango_cairo_show_layout)(cr, t.layout);
            };
            let divider = |y: i32| {
                let inset = self.sc(14.0) as f64;
                (c.cairo_rectangle)(cr, inset, y as f64, w - 2.0 * inset, self.sc(1.0).max(1) as f64);
                (c.cairo_set_source_rgba)(cr, LINE.0, LINE.1, LINE.2, 1.0);
                (c.cairo_fill)(cr);
            };
            let text_x = self.sc(18.0) + self.icon.w + self.sc(8.0);
            for (i, (title, sub)) in self.rows.iter().take(self.shown).enumerate() {
                let y0 = self.row_h * i as i32;
                if i > 0 {
                    divider(y0);
                }
                put(&self.icon, FG, self.sc(18.0), y0, self.row_h);
                put(title, FG, text_x, y0, self.row_h);
                if sub.w > 0 {
                    put(sub, FG_DIM, text_x + title.w + self.sc(14.0), y0, self.row_h);
                }
            }
            if self.has_more {
                let y0 = self.row_h * self.shown as i32;
                divider(y0);
                put(&self.more, FG_DIM, text_x, y0, self.h - y0);
            }
            (c.cairo_destroy)(cr);
            (c.cairo_surface_flush)(self.surface);
            (self.x.XFlush)(self.dpy);
        }
    }

    /// Reads a property of 32-bit items (returned as longs by Xlib).
    unsafe fn longs(&self, w: Window, name: &std::ffi::CStr, kind: Atom, max: c_long) -> Vec<c_ulong> {
        unsafe {
            let prop = (self.x.XInternAtom)(self.dpy, name.as_ptr(), 1);
            if prop == 0 {
                return Vec::new();
            }
            let (mut ty, mut fmt, mut n, mut after, mut data) = (0, 0, 0, 0, null_mut());
            let ok = (self.x.XGetWindowProperty)(self.dpy, w, prop, 0, max, 0, kind, &mut ty, &mut fmt, &mut n, &mut after, &mut data) == 0;
            let mut out = Vec::new();
            if ok && !data.is_null() {
                if fmt == 32 {
                    out.extend_from_slice(std::slice::from_raw_parts(data.cast::<c_ulong>(), n as usize));
                }
                (self.x.XFree)(data.cast());
            }
            out
        }
    }

    /// A window's title (`_NET_WM_NAME`, else `WM_NAME`).
    unsafe fn title(&self, w: Window) -> String {
        unsafe {
            let utf8 = (self.x.XInternAtom)(self.dpy, c"UTF8_STRING".as_ptr(), 0);
            const XA_STRING: Atom = 31;
            for (name, kind) in [(c"_NET_WM_NAME", utf8), (c"WM_NAME", XA_STRING)] {
                let prop = (self.x.XInternAtom)(self.dpy, name.as_ptr(), 1);
                if prop == 0 {
                    continue;
                }
                let (mut ty, mut fmt, mut n, mut after, mut data) = (0, 0, 0, 0, null_mut());
                let ok = (self.x.XGetWindowProperty)(self.dpy, w, prop, 0, 256, 0, kind, &mut ty, &mut fmt, &mut n, &mut after, &mut data) == 0;
                if ok && !data.is_null() {
                    let s = if fmt == 8 { String::from_utf8_lossy(std::slice::from_raw_parts(data, n as usize)).into_owned() } else { String::new() };
                    (self.x.XFree)(data.cast());
                    if !s.is_empty() {
                        return s;
                    }
                }
            }
            String::new()
        }
    }

    /// Brings the session's window to the front: a window managed by the window manager
    /// whose `_NET_WM_PID` is the nearest ancestor of the hook (with several, the one whose
    /// title names the project). Asked of the window manager with `_NET_ACTIVE_WINDOW`.
    unsafe fn activate(&self, item: &Item, time: c_ulong) -> bool {
        unsafe {
            const XA_CARDINAL: Atom = 6;
            const XA_WINDOW: Atom = 33;
            let clients = self.longs(self.root, c"_NET_CLIENT_LIST", XA_WINDOW, 4096);
            let owned: Vec<(Window, c_ulong)> = clients.iter().filter_map(|&w| self.longs(w as Window, c"_NET_WM_PID", XA_CARDINAL, 1).first().map(|&pid| (w as Window, pid))).collect();
            let project = item.project.to_lowercase();
            let pick = item.pids.iter().find_map(|&pid| {
                let wins: Vec<Window> = owned.iter().filter(|(_, p)| *p == pid as c_ulong).map(|(w, _)| *w).collect();
                let named = wins.iter().find(|&&w| !project.is_empty() && self.title(w).to_lowercase().contains(&project));
                named.or(wins.first()).copied()
            });
            let Some(win) = pick else { return false };
            let active = (self.x.XInternAtom)(self.dpy, c"_NET_ACTIVE_WINDOW".as_ptr(), 0);
            // XClientMessageEvent: type, serial, send_event, display, window, message_type,
            // format, then data.l[5]: source (2 = pager, i.e. on the user's behalf), time
            let mut ev = XEvent([0; 24]);
            const CLIENT_MESSAGE: c_long = 33;
            ev.0[0] = CLIENT_MESSAGE;
            ev.0[4] = win as c_long;
            ev.0[5] = active as c_long;
            ev.0[6] = 32;
            ev.0[7] = 2;
            ev.0[8] = time as c_long;
            const SUBSTRUCTURE_NOTIFY: c_long = 1 << 19;
            const SUBSTRUCTURE_REDIRECT: c_long = 1 << 20;
            (self.x.XSendEvent)(self.dpy, self.root, 0, SUBSTRUCTURE_NOTIFY | SUBSTRUCTURE_REDIRECT, &mut ev);
            (self.x.XFlush)(self.dpy);
            true
        }
    }

    /// Event loop: X events and banner-socket messages on one thread (Xlib is not
    /// thread-safe), re-raising the window whenever nothing happened for a while.
    unsafe fn run(&mut self, listener: UnixListener) {
        unsafe {
            let _ = listener.set_nonblocking(true);
            self.relayout();
            (self.x.XMapRaised)(self.dpy, self.win);
            (self.x.XFlush)(self.dpy);
            let xfd = (self.x.XConnectionNumber)(self.dpy);
            loop {
                while (self.x.XPending)(self.dpy) > 0 {
                    let mut ev = XEvent([0; 24]);
                    (self.x.XNextEvent)(self.dpy, &mut ev);
                    const EXPOSE: c_int = 12;
                    const BUTTON_RELEASE: c_int = 5;
                    match (ev.kind(), ev.button()) {
                        (EXPOSE, _) => self.draw(),
                        // a click brings that row's session to the front and removes the row
                        // (the "+N" line does nothing)
                        (BUTTON_RELEASE, 1) => {
                            let row = (ev.y().max(0) / self.row_h.max(1)) as usize;
                            if let Some(item) = self.items.take_row(row) {
                                self.activate(&item, ev.time());
                            }
                            let left = !self.items.is_empty();
                            self.refresh(left);
                        }
                        (BUTTON_RELEASE, 3) => quit(), // right-click clears everything
                        _ => {}
                    }
                }
                let mut fds = [PollFd { fd: xfd, events: POLLIN, revents: 0 }, PollFd { fd: listener.as_raw_fd(), events: POLLIN, revents: 0 }];
                match poll(fds.as_mut_ptr(), 2, RAISE_EVERY_MS) {
                    0 => {
                        (self.x.XRaiseWindow)(self.dpy, self.win);
                        (self.x.XFlush)(self.dpy);
                    }
                    n if n > 0 => {
                        if fds[0].revents & (POLLERR | POLLHUP) != 0 {
                            quit(); // the X server went away
                        }
                        if fds[1].revents & POLLIN != 0 {
                            while let Ok((stream, _)) = listener.accept() {
                                if let Some(msg) = unix::read_msg(stream) {
                                    let left = self.items.apply(msg);
                                    self.refresh(left);
                                }
                            }
                        }
                    }
                    _ => {} // EINTR
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_corner_insets() {
        let rows = corner_insets(42, 10);
        assert_eq!(rows.len(), 42);
        assert!(rows[0] > 0 && rows[0] <= 10);
        assert_eq!(rows[21], 0);
        assert_eq!(rows[10], 0);
        assert_eq!(rows.first(), rows.last()); // symmetric
        assert!(rows.windows(2).take(9).all(|w| w[0] >= w[1])); // narrowing toward the middle
    }
}
