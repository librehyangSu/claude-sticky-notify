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
        // another hook started a banner at the same moment; without a usable socket at all,
        // fall back to a desktop notification rather than show nothing
        if !unix::send(&msg)
            && let Msg::Show(item) = msg
        {
            notify(&item);
        }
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

/// XEvent is a 24-long union; only the few fields below are read.
#[repr(C)]
struct XEvent([c_long; 24]);
impl XEvent {
    fn kind(&self) -> c_int {
        self.0[0] as c_int
    }
    /// XButtonEvent.y (offset 68 on LP64), relative to the window
    /// XButtonEvent / XMotionEvent .x_root and .y_root (offsets 72 and 76 on LP64)
    fn root_xy(&self) -> (c_int, c_int) {
        let at = |off: usize| unsafe { *(self.0.as_ptr().cast::<u8>().add(off).cast::<c_int>()) };
        (at(72), at(76))
    }
    fn y(&self) -> c_int {
        unsafe { *(self.0.as_ptr().cast::<u8>().add(68).cast::<c_int>()) }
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
    fn cairo_push_group(Ptr);
    fn cairo_pop_group_to_source(Ptr);
    fn cairo_paint_with_alpha(Ptr, f64);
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

/// Dark mode as GNOME (and desktops that follow its setting) or `GTK_THEME` report it.
fn desktop_prefers_dark() -> bool {
    if let Ok(t) = std::env::var("GTK_THEME") {
        return t.to_ascii_lowercase().ends_with(":dark");
    }
    Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("prefer-dark"))
}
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

/// A press on the banner: pointer and window position at the press (root coordinates),
/// and whether it became a drag.
#[derive(Clone, Copy)]
struct Drag {
    start: (i32, i32),
    origin: (i32, i32),
    moving: bool,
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
    /// "dismiss", at the right end of every row
    hint: Text,
    /// where every row's sub starts, so subs line up in one column
    x_sub: i32,
    items: Items,
    shown: usize,
    has_more: bool,
    row_h: i32,
    w: i32,
    h: i32,
    /// where the window is (top-left, root coordinates)
    wx: i32,
    wy: i32,
    opacity: f64,
    pal: &'static crate::theme::Palette,
    /// Saved position (fractions of the work area), None for top center.
    pos: Option<(f64, f64)>,
    /// Dragged during this banner's life: stay on the monitor it was dragged to.
    dragged: bool,
    drag: Option<Drag>,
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
            const BUTTON1_MOTION: c_long = 1 << 8;
            const XC_HAND2: c_uint = 60;
            let mut attrs: XSetWindowAttributes = std::mem::zeroed();
            let pal = crate::theme::palette(desktop_prefers_dark);
            let bg = pal.bg;
            attrs.background_pixel = if argb { 0 } else { (bg.0 as c_ulong) << 16 | (bg.1 as c_ulong) << 8 | bg.2 as c_ulong };
            attrs.border_pixel = 0;
            attrs.override_redirect = 1; // no focus, no decorations, our own position
            attrs.event_mask = EXPOSURE | BUTTON_PRESS | BUTTON_RELEASE | BUTTON1_MOTION;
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
            let hint = text(c"Sans", 12.0);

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
                hint,
                x_sub: 0,
                items: Items::default(),
                shown: 0,
                has_more: false,
                row_h: 0,
                w: 0,
                h: 0,
                wx: 0,
                wy: 0,
                opacity: crate::config::opacity(),
                pal,
                pos: crate::config::position(),
                dragged: false,
                drag: None,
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

    /// Lays the items out as rows (newest first), resizes, and places the banner on the monitor
    /// with the mouse pointer (or the one it was dragged to): top center, or the saved position.
    unsafe fn relayout(&mut self) {
        unsafe {
            let mut icon = self.icon;
            self.set_text(&mut icon, ICON);
            self.icon = icon;
            let mut hint = self.hint;
            self.set_text(&mut hint, crate::texts().hint);
            self.hint = hint;
            let text_x = self.sc(18.0) + self.icon.w + self.sc(8.0);
            let mut rows = std::mem::take(&mut self.rows);
            let (mut max_title, mut max_sub) = (0, 0);
            for (item, (title, sub)) in self.items.visible().iter().zip(rows.iter_mut()) {
                self.set_text(title, &item.title);
                self.set_text(sub, &item.sub);
                if item.sub.is_empty() {
                    sub.w = 0;
                }
                max_title = max_title.max(title.w);
                max_sub = max_sub.max(sub.w);
            }
            self.rows = rows;
            // three columns: icon and title, project and session, hint
            self.x_sub = text_x + max_title + self.sc(14.0);
            let sub_w = if max_sub > 0 { self.sc(14.0) + max_sub } else { 0 };
            let w = text_x + max_title + sub_w + self.sc(24.0) + self.hint.w + self.sc(20.0);
            self.shown = self.items.visible().len();
            let label = self.items.more_label();
            self.has_more = label.is_some();
            let mut more = self.more;
            self.set_text(&mut more, label.as_deref().unwrap_or(""));
            self.more = more;

            self.row_h = self.sc(ROW_HEIGHT);
            self.w = w;
            self.h = self.row_h * self.shown as i32 + if self.has_more { self.sc(FOOTER_HEIGHT) } else { 0 };

            let area = self.work_area();
            let (x, y) = crate::place::place(area, self.w as f64, self.h as f64, self.pos, self.sc(10.0) as f64);
            (self.wx, self.wy) = (x as i32, y as i32);
            (self.x.XMoveResizeWindow)(self.dpy, self.win, self.wx, self.wy, self.w as c_uint, self.h as c_uint);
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

    /// The work area of the monitor with the mouse pointer, or of the one the banner was
    /// dragged to.
    unsafe fn work_area(&self) -> crate::place::Rect {
        unsafe {
            let (px, py) = if self.dragged {
                (self.wx + self.w / 2, self.wy + self.h / 2)
            } else {
                let (mut r, mut c, mut px, mut py, mut wx, mut wy, mut m) = (0, 0, 0, 0, 0, 0, 0);
                (self.x.XQueryPointer)(self.dpy, self.root, &mut r, &mut c, &mut px, &mut py, &mut wx, &mut wy, &mut m);
                (px, py)
            };
            let (mx, my, mw, mh) = self.monitor_at(px, py);
            let top = self.work_area_top(my, mh);
            crate::place::Rect { x: mx as f64, y: top as f64, w: mw as f64, h: (my + mh - top) as f64 }
        }
    }

    /// Saves where the banner was dropped, relative to the work area of its monitor.
    unsafe fn save_position(&mut self) {
        self.dragged = true;
        let area = unsafe { self.work_area() };
        let (fx, fy) = crate::place::fractions(area, self.wx as f64, self.wy as f64, self.w as f64);
        crate::config::save_position(fx, fy);
        self.pos = Some((fx, fy));
    }

    unsafe fn monitor_at(&self, px: i32, py: i32) -> (i32, i32, i32, i32) {
        unsafe {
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
            // translucent banner: draw it as one group, then paint that with the opacity
            // (needs a compositor; a shaped window without one is always opaque)
            let translucent = self.argb && self.opacity < 1.0;
            if translucent {
                (c.cairo_push_group)(cr);
            }
            let (w, h, r) = (self.w as f64, self.h as f64, self.sc(10.0) as f64);
            let deg = std::f64::consts::PI / 180.0;
            let pal = self.pal;
            let set = |color: crate::theme::Rgb| {
                let (r, g, b) = color.f();
                (c.cairo_set_source_rgba)(cr, r, g, b, 1.0);
            };
            // the outline, then the background one pixel inside it
            let rounded = |i: f64| {
                let r = r - i;
                (c.cairo_new_sub_path)(cr);
                (c.cairo_arc)(cr, w - i - r, i + r, r, -90.0 * deg, 0.0);
                (c.cairo_arc)(cr, w - i - r, h - i - r, r, 0.0, 90.0 * deg);
                (c.cairo_arc)(cr, i + r, h - i - r, r, 90.0 * deg, 180.0 * deg);
                (c.cairo_arc)(cr, i + r, i + r, r, 180.0 * deg, 270.0 * deg);
                (c.cairo_close_path)(cr);
                (c.cairo_fill)(cr);
            };
            set(pal.border);
            rounded(0.0);
            set(pal.bg);
            rounded(self.sc(1.0).max(1) as f64);

            let put = |t: &Text, color: crate::theme::Rgb, x: i32, y0: i32, band: i32| {
                (c.cairo_move_to)(cr, x as f64, (y0 + (band - t.h) / 2) as f64);
                set(color);
                (self.pc.pango_cairo_update_layout)(cr, t.layout);
                (self.pc.pango_cairo_show_layout)(cr, t.layout);
            };
            let divider = |y: i32| {
                let inset = self.sc(14.0) as f64;
                (c.cairo_rectangle)(cr, inset, y as f64, w - 2.0 * inset, self.sc(1.0).max(1) as f64);
                set(pal.line);
                (c.cairo_fill)(cr);
            };
            let text_x = self.sc(18.0) + self.icon.w + self.sc(8.0);
            for (i, (title, sub)) in self.rows.iter().take(self.shown).enumerate() {
                let y0 = self.row_h * i as i32;
                if i > 0 {
                    divider(y0);
                }
                put(&self.icon, pal.icon, self.sc(18.0), y0, self.row_h);
                put(title, pal.fg, text_x, y0, self.row_h);
                if sub.w > 0 {
                    put(sub, pal.fg_dim, self.x_sub, y0, self.row_h);
                }
                put(&self.hint, pal.fg_dim, self.w - self.sc(20.0) - self.hint.w, y0, self.row_h);
            }
            if self.has_more {
                let y0 = self.row_h * self.shown as i32;
                divider(y0);
                put(&self.more, pal.fg_dim, text_x, y0, self.h - y0);
            }
            if translucent {
                (c.cairo_pop_group_to_source)(cr);
                (c.cairo_paint_with_alpha)(cr, self.opacity);
            }
            (c.cairo_destroy)(cr);
            (c.cairo_surface_flush)(self.surface);
            (self.x.XFlush)(self.dpy);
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
                    const BUTTON_PRESS: c_int = 4;
                    const BUTTON_RELEASE: c_int = 5;
                    const MOTION_NOTIFY: c_int = 6;
                    match (ev.kind(), ev.button()) {
                        (EXPOSE, _) => self.draw(),
                        // a press may become a drag (move the banner) or stay a click
                        (BUTTON_PRESS, 1) => self.drag = Some(Drag { start: ev.root_xy(), origin: (self.wx, self.wy), moving: false }),
                        (MOTION_NOTIFY, _) => {
                            if let Some(d) = self.drag.as_mut() {
                                let (px, py) = ev.root_xy();
                                let (dx, dy) = (px - d.start.0, py - d.start.1);
                                d.moving = d.moving || crate::place::is_drag(dx as f64, dy as f64, self.scale);
                                if d.moving {
                                    (self.wx, self.wy) = (d.origin.0 + dx, d.origin.1 + dy);
                                    (self.x.XMoveResizeWindow)(self.dpy, self.win, self.wx, self.wy, self.w as c_uint, self.h as c_uint);
                                }
                            }
                        }
                        (BUTTON_RELEASE, 1) if self.drag.take().is_some_and(|d| d.moving) => {
                            // dropped: remember the place (and keep it on screen)
                            self.save_position();
                            self.relayout();
                        }
                        // a click removes that row's item (the "+N" line does nothing)
                        (BUTTON_RELEASE, 1) => {
                            let row = (ev.y().max(0) / self.row_h.max(1)) as usize;
                            let left = self.items.remove_row(row);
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
