//! Palette -> derived colors for the interface (filefinder's soft cards).

use crate::theme::Theme;

pub type Rgb = [u8; 3];

pub fn parse_hex(hex: &str) -> Rgb {
    let h = hex.trim_start_matches('#');
    let full: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    let n = u32::from_str_radix(&full, 16).unwrap_or(0);
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round().clamp(0.0, 255.0) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

pub fn luminance(c: Rgb) -> f64 {
    let ch = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
}

pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Nudge `color` away from `bg` (toward white or black) until it reaches `min` contrast.
pub fn ensure_contrast(color: Rgb, bg: Rgb, min: f64) -> Rgb {
    if contrast(color, bg) >= min {
        return color;
    }
    let target = if luminance(bg) < 0.5 { [255, 255, 255] } else { [0, 0, 0] };
    let mut t = 0.08;
    while t <= 1.0001 {
        let c = mix(color, target, t);
        if contrast(c, bg) >= min {
            return c;
        }
        t += 0.08;
    }
    target
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Rgb,
    pub fg: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub strong: Rgb,
    /// c1..c6 (index 0 unused) after the contrast check.
    pub c: [Rgb; 7],
    /// Raw color0..color15 from the theme, for highlight colors.
    pub raw: Vec<Rgb>,
}

impl Palette {
    pub fn from_theme(t: &Theme) -> Palette {
        let bg = parse_hex(&t.bg);
        let fg = ensure_contrast(parse_hex(&t.fg), bg, 7.0);
        let accent = ensure_contrast(parse_hex(&t.accent), bg, 4.5);
        let dark = luminance(bg) < 0.5;
        let strong = mix(fg, if dark { [255; 3] } else { [0; 3] }, 0.35);
        let mut c = [fg; 7];
        for (i, slot) in c.iter_mut().enumerate().skip(1) {
            *slot = ensure_contrast(t.colors.get(i).map(|s| parse_hex(s)).unwrap_or(fg), bg, 4.5);
        }
        Palette {
            dark,
            bg,
            fg,
            muted: ensure_contrast(parse_hex(&t.muted), bg, 3.2),
            accent,
            strong,
            c,
            raw: t.colors.iter().map(|s| parse_hex(s)).collect(),
        }
    }

    /// A theme slot name ("color3", "accent", "#ffcc00") to a color.
    pub fn resolve(&self, key: &str) -> Option<Rgb> {
        match key {
            "accent" => Some(self.accent),
            "foreground" | "fg" => Some(self.fg),
            "background" | "bg" => Some(self.bg),
            k if k.starts_with('#') && (k.len() == 7 || k.len() == 4) => Some(parse_hex(k)),
            k => {
                let n: usize = k.strip_prefix("color")?.parse().ok()?;
                self.raw.get(n).copied()
            }
        }
    }

    /// The color a highlight setting stands for. Theme colors are made as light as marker
    /// ink, keeping their hue: highlights multiply with the page, so a dark one would hide the
    /// text. An explicit #rrggbb is taken as it is.
    pub fn marker(&self, key: &str) -> Option<Rgb> {
        let c = self.resolve(key)?;
        Some(if key.starts_with('#') { c } else { marker_ink(c) })
    }

    /// Colors for the interface, by name. filefinder's layering: the window is the plain
    /// background, cards stand a step off it, popovers a step more; every share is mixed
    /// opaque so layers never add up.
    pub fn ui(&self) -> Vec<(&'static str, String)> {
        let card = mix(self.bg, self.fg, 0.06);
        let pop = mix(self.bg, self.fg, 0.11);
        [
            ("ground", self.bg),
            ("card", card),
            ("pop", pop),
            ("well", mix(card, self.fg, 0.08)),
            ("hover", mix(card, self.fg, 0.07)),
            ("popHover", mix(pop, self.fg, 0.08)),
            ("button", mix(pop, self.fg, 0.12)),
            ("chosen", mix(card, self.fg, 0.24)),
            ("current", mix(card, self.accent, 0.2)),
            ("focusRow", mix(pop, self.accent, 0.3)),
            ("edge", mix(pop, self.fg, 0.16)),
            ("line", mix(card, self.fg, 0.1)),
            ("fg", self.fg),
            ("bright", self.strong),
            ("muted", ensure_contrast(self.muted, card, 4.0)),
            ("faint", mix(card, self.fg, 0.34)),
            ("accent", self.accent),
        ]
        .into_iter()
        .map(|(n, c)| (n, hex(c)))
        .collect()
    }
}

/// "#d8a25e"
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Hue (0..360), saturation and lightness (0..1).
fn hsl(c: Rgb) -> (f64, f64, f64) {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let h = if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, d / (1.0 - (2.0 * l - 1.0).abs()), l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n: f64| {
        let k = (n + h / 30.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    })
}

fn marker_ink(c: Rgb) -> Rgb {
    let (h, s, l) = hsl(c);
    from_hsl(h, if s < 0.1 { s } else { s.max(0.6) }, l.max(0.76))
}

/// A plain name for a color from its hue ("Orange"), for theme slots whose color varies.
pub fn color_name(c: Rgb) -> &'static str {
    let (h, sat, l) = hsl(c);
    if sat < 0.18 {
        return if l > 0.8 { "White" } else if l < 0.2 { "Black" } else { "Gray" };
    }
    match h {
        h if h < 15.0 => "Red",
        h if h < 45.0 => "Orange",
        h if h < 68.0 => "Yellow",
        h if h < 160.0 => "Green",
        h if h < 200.0 => "Cyan",
        h if h < 255.0 => "Blue",
        h if h < 290.0 => "Purple",
        h if h < 335.0 => "Pink",
        _ => "Red",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_round_trips() {
        for c in [[86, 113, 154], [224, 175, 104], [0, 0, 0], [255, 0, 128], [200, 200, 200]] {
            let (h, s, l) = hsl(c);
            let back = from_hsl(h, s, l);
            assert!(c.iter().zip(back).all(|(a, b)| a.abs_diff(b) <= 1), "{c:?} {back:?}");
        }
    }

    #[test]
    fn text_stays_readable_under_marker_ink() {
        for c in [[86, 113, 154], [92, 90, 110], [40, 10, 10], [224, 175, 104]] {
            assert!(contrast(marker_ink(c), [0, 0, 0]) > 7.0, "{c:?}");
        }
    }
}
