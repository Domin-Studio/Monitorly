//! Colour arithmetic for deriving readable text from an arbitrary palette.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

pub const WHITE: Rgb = Rgb { r: 255.0, g: 255.0, b: 255.0, a: 1.0 };
pub const BLACK: Rgb = Rgb { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

/// WCAG AA for text, with a little room for hex rounding.
pub const TEXT: f64 = 4.55;
/// WCAG AA for controls and graphics.
pub const GRAPHIC: f64 = 3.05;

impl Rgb {
    /// Accepts `#rrggbb` and `#rrggbbaa` only.
    pub fn parse(s: &str) -> Option<Self> {
        let hex = s.strip_prefix('#')?;
        if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let at = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(f64::from);
        let a = if hex.len() == 8 { at(6)? / 255.0 } else { 1.0 };
        Some(Self { r: at(0)?, g: at(2)?, b: at(4)?, a })
    }

    pub fn hex(self) -> String {
        let c = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        let base = format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b));
        if self.a < 1.0 { format!("{base}{:02x}", c(self.a * 255.0)) } else { base }
    }

    /// `amount` of `other` blended into `self`; the result is opaque.
    pub fn mix(self, other: Self, amount: f64) -> Self {
        let m = |a: f64, b: f64| a + (b - a) * amount;
        Self { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: 1.0 }
    }

    /// Flattens a translucent colour onto an opaque one.
    pub fn over(self, below: Self) -> Self {
        below.mix(self, self.a)
    }

    fn luminance(self) -> f64 {
        let c = |v: f64| {
            let v = v / 255.0;
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * c(self.r) + 0.7152 * c(self.g) + 0.0722 * c(self.b)
    }

    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The colour itself when it reaches `target` on every background, otherwise the nearest
    /// tint or shade that does (or the best one available).
    pub fn ensure(self, backgrounds: &[Self], target: f64) -> Self {
        let worst = |c: Self| backgrounds.iter().map(|b| c.contrast(*b)).fold(f64::INFINITY, f64::min);
        if worst(self) >= target {
            return self;
        }
        let pole = if worst(BLACK) > worst(WHITE) { BLACK } else { WHITE };
        (1..=20).map(|i| self.mix(pole, f64::from(i) / 20.0)).find(|c| worst(*c) >= target).unwrap_or(pole)
    }

    /// Readable text for this background: white where it passes, otherwise a dark shade of the hue.
    pub fn readable(self) -> Self {
        if self.contrast(WHITE) >= TEXT {
            return WHITE;
        }
        let ink = self.mix(BLACK, 0.86);
        if self.contrast(ink) >= TEXT { ink } else { BLACK }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_hex() {
        assert_eq!(Rgb::parse("#ff000080").unwrap().hex(), "#ff000080");
        for bad in ["", "red", "#fff", "#gggggg", "#12345", "#ffffff;}", "#ффф"] {
            assert!(Rgb::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn readable_text_passes_aa_on_any_colour() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let bg = Rgb { r: r.into(), g: g.into(), b: b.into(), a: 1.0 };
                    assert!(bg.contrast(bg.readable()) >= 4.5, "{}", bg.hex());
                    let fixed = bg.ensure(&[WHITE], TEXT);
                    assert!(fixed.contrast(WHITE) >= 4.5);
                }
            }
        }
    }
}
