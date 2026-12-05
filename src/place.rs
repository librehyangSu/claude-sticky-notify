//! Where the banner goes on a screen: top center by default, or where the user dragged it,
//! kept as fractions of the work area so it survives resolution, DPI and monitor changes.
//! Coordinates here grow right and down (Windows and X11; macOS converts).

/// A rectangle: left, top, width, height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Top-left corner for a banner of `w` x `h` in the work area `area`: at the saved
/// position (`pos`), or top center `margin` below the top; always fully inside the area.
pub fn place(area: Rect, w: f64, h: f64, pos: Option<(f64, f64)>, margin: f64) -> (f64, f64) {
    let (x, y) = match pos {
        Some((fx, fy)) => (area.x + fx * area.w - w / 2.0, area.y + fy * area.h),
        None => (area.x + (area.w - w) / 2.0, area.y + margin),
    };
    let clamp = |v: f64, lo: f64, span: f64| v.min(lo + span).max(lo); // stick to the top/left if too big
    (clamp(x, area.x, area.w - w).round(), clamp(y, area.y, area.h - h).round())
}

/// The position to save for a banner whose top-left corner is at (`x`, `y`).
pub fn fractions(area: Rect, x: f64, y: f64, w: f64) -> (f64, f64) {
    let fx = (x + w / 2.0 - area.x) / area.w.max(1.0);
    let fy = (y - area.y) / area.h.max(1.0);
    (fx.clamp(0.0, 1.0), fy.clamp(0.0, 1.0))
}

/// How far the pointer must move before a press becomes a drag (a smaller move is a click).
pub const DRAG_THRESHOLD: f64 = 5.0;

pub fn is_drag(dx: f64, dy: f64, scale: f64) -> bool {
    dx.abs().max(dy.abs()) > DRAG_THRESHOLD * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0.0, y: 40.0, w: 1920.0, h: 1000.0 };

    #[test]
    fn default_is_top_center() {
        assert_eq!(place(AREA, 300.0, 42.0, None, 14.0), (810.0, 54.0));
    }

    #[test]
    fn saved_position_roundtrips() {
        let (fx, fy) = fractions(AREA, 100.0, 540.0, 300.0);
        assert_eq!(place(AREA, 300.0, 42.0, Some((fx, fy)), 14.0), (100.0, 540.0));
        // on a smaller screen the same fractions land in the same relative spot
        let small = Rect { x: 1920.0, y: 0.0, w: 1280.0, h: 680.0 };
        let (x, y) = place(small, 300.0, 42.0, Some((fx, fy)), 14.0);
        assert!((x - (1920.0 + 1280.0 * fx - 150.0)).abs() <= 1.0 && (y - 680.0 * fy).abs() <= 1.0);
    }

    #[test]
    fn stays_inside_the_work_area() {
        assert_eq!(place(AREA, 300.0, 42.0, Some((1.0, 1.0)), 14.0), (1620.0, 998.0));
        assert_eq!(place(AREA, 300.0, 42.0, Some((0.0, 0.0)), 14.0), (0.0, 40.0));
        // taller than the screen: keep the top visible
        assert_eq!(place(AREA, 300.0, 2000.0, Some((0.5, 0.5)), 14.0).1, 40.0);
        // dragged half off the screen: saved fractions stay within 0..=1
        assert_eq!(fractions(AREA, -500.0, -100.0, 300.0), (0.0, 0.0));
    }

    #[test]
    fn small_moves_are_clicks() {
        assert!(!is_drag(3.0, -4.0, 1.0));
        assert!(is_drag(0.0, 6.0, 1.0));
        assert!(!is_drag(6.0, 0.0, 1.5)); // scaled threshold on HiDPI
    }
}
