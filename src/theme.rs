//! Banner colors. `clay` (the default) is Claude's color with white text; `light` and
//! `dark` are neutral, with only the ✻ mark in clay; `auto` picks light or dark like the OS.
//! The colors come from the Claude desktop app's own palette.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Components from 0 to 1, for cairo and AppKit.
    #[allow(dead_code)]
    pub fn f(self) -> (f64, f64, f64) {
        (self.0 as f64 / 255.0, self.1 as f64 / 255.0, self.2 as f64 / 255.0)
    }
}

pub struct Palette {
    pub bg: Rgb,
    /// Window outline (the same as `bg` where none is wanted).
    pub border: Rgb,
    /// Divider between rows.
    pub line: Rgb,
    pub fg: Rgb,
    /// Project name, hint and the "+N" line.
    pub fg_dim: Rgb,
    /// The ✻ mark.
    pub icon: Rgb,
}

/// Claude's clay. Brighter than WCAG AA allows for white text (3.1:1), kept for its look;
/// `light` and `dark` are the high-contrast choices.
pub const CLAY: Palette = Palette {
    bg: Rgb(0xD9, 0x77, 0x57),
    border: Rgb(0xD9, 0x77, 0x57),
    line: Rgb(0xE6, 0x95, 0x7B),
    fg: Rgb(0xFF, 0xFF, 0xFF),
    fg_dim: Rgb(0xFB, 0xE1, 0xD6),
    icon: Rgb(0xFF, 0xFF, 0xFF),
};

pub const LIGHT: Palette = Palette {
    bg: Rgb(0xFF, 0xFF, 0xFF),
    border: Rgb(0xDE, 0xDC, 0xD5),
    line: Rgb(0xEB, 0xE9, 0xE3),
    fg: Rgb(0x1F, 0x1E, 0x1D),
    fg_dim: Rgb(0x73, 0x72, 0x6C),
    icon: Rgb(0xC6, 0x61, 0x3F),
};

pub const DARK: Palette = Palette {
    bg: Rgb(0x26, 0x26, 0x24),
    border: Rgb(0x3D, 0x3D, 0x3A),
    line: Rgb(0x3A, 0x3A, 0x37),
    fg: Rgb(0xF0, 0xEE, 0xE6),
    fg_dim: Rgb(0xA6, 0xA3, 0x9A),
    icon: Rgb(0xD9, 0x77, 0x57),
};

/// The palette for the `theme` setting; `os_dark` is asked only for `auto`.
pub fn palette(os_dark: impl FnOnce() -> bool) -> &'static Palette {
    match crate::config::get("theme").as_str() {
        "light" => &LIGHT,
        "dark" => &DARK,
        "auto" if os_dark() => &DARK,
        "auto" => &LIGHT,
        _ => &CLAY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Rgb) -> f64 {
        let lin = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
    }

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// WCAG AA: 4.5:1 for text, 3:1 for the mark (clay is the exception, by choice).
    #[test]
    fn light_and_dark_meet_aa() {
        for (name, p) in [("light", &LIGHT), ("dark", &DARK)] {
            assert!(contrast(p.fg, p.bg) >= 4.5, "{name} title");
            assert!(contrast(p.fg_dim, p.bg) >= 4.5, "{name} hint");
            assert!(contrast(p.icon, p.bg) >= 3.0, "{name} icon");
        }
    }
}
