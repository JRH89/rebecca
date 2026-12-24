//! Colors: names, shades, mixing, and working out which text color stays readable on top.

/// A color with channels from 0 to 255 and opacity from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

pub const WHITE: Rgb = Rgb::new(255.0, 255.0, 255.0);
pub const BLACK: Rgb = Rgb::new(0.0, 0.0, 0.0);
/// The near-black used for text.
pub const INK: Rgb = Rgb::new(28.0, 27.0, 34.0);

/// Colors you can use by name, with no quotes.
pub const PALETTE: &[(&str, &str)] = &[
    ("purple", "#7c3aed"),
    ("violet", "#8b5cf6"),
    ("indigo", "#4f46e5"),
    ("navy", "#1e3a8a"),
    ("blue", "#2563eb"),
    ("sky", "#0ea5e9"),
    ("cyan", "#06b6d4"),
    ("ocean", "#0e7490"),
    ("teal", "#0d9488"),
    ("mint", "#34d399"),
    ("green", "#15803d"),
    ("lime", "#84cc16"),
    ("yellow", "#facc15"),
    ("gold", "#ca8a04"),
    ("orange", "#ea580c"),
    ("peach", "#fdba74"),
    ("coral", "#fb7185"),
    ("red", "#dc2626"),
    ("pink", "#db2777"),
    ("magenta", "#c026d3"),
    ("lavender", "#c4b5fd"),
    ("brown", "#92400e"),
    ("sand", "#e7dcc8"),
    ("cream", "#fdf6e3"),
    ("white", "#ffffff"),
    ("silver", "#cbd5e1"),
    ("gray", "#6b7280"),
    ("ink", "#27272a"),
    ("night", "#0f0f1a"),
    ("black", "#000000"),
];

/// `purple.light` and friends: a name, the color to mix in, and how much of it.
pub const SHADES: &[&str] = &["pale", "lighter", "light", "dark", "darker", "soft"];

impl Rgb {
    pub const fn new(r: f64, g: f64, b: f64) -> Self {
        Rgb { r, g, b, a: 1.0 }
    }

    /// `#abc`, `#abcd`, `#aabbcc` or `#aabbccdd`.
    pub fn hex(text: &str) -> Option<Rgb> {
        let h = text.strip_prefix('#')?;
        if !h.is_ascii() || !matches!(h.len(), 3 | 4 | 6 | 8) {
            return None;
        }
        let step = if h.len() < 6 { 1 } else { 2 };
        let mut v = [0.0, 0.0, 0.0, 255.0];
        for (slot, i) in v.iter_mut().zip((0..h.len()).step_by(step)) {
            let part = &h[i..i + step];
            let n = u8::from_str_radix(part, 16).ok()?;
            *slot = f64::from(if step == 1 { n * 17 } else { n });
        }
        Some(Rgb {
            r: v[0],
            g: v[1],
            b: v[2],
            a: v[3] / 255.0,
        })
    }

    pub fn css(self) -> String {
        let c = |x: f64| x.round().clamp(0.0, 255.0) as u8;
        let mut s = format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b));
        if self.a < 0.999 {
            s.push_str(&format!("{:02x}", c(self.a * 255.0)));
        }
        s
    }

    /// This color with `amount` (0 to 1) of `other` stirred in.
    pub fn mix(self, other: Rgb, amount: f64) -> Rgb {
        let m = |a: f64, b: f64| a + (b - a) * amount;
        Rgb {
            r: m(self.r, other.r),
            g: m(self.g, other.g),
            b: m(self.b, other.b),
            a: m(self.a, other.a),
        }
    }

    pub fn fade(self, a: f64) -> Rgb {
        Rgb {
            a: self.a * a,
            ..self
        }
    }

    /// Relative luminance, as defined by WCAG.
    fn luminance(self) -> f64 {
        let c = |x: f64| {
            let x = x / 255.0;
            if x <= 0.040_45 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * c(self.r) + 0.7152 * c(self.g) + 0.0722 * c(self.b)
    }

    /// From 1 (the same) to 21 (black on white).
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    pub fn is_dark(self) -> bool {
        self.contrast(WHITE) > self.contrast(BLACK)
    }

    /// White or near-black, whichever reads better on this color.
    pub fn ink(self) -> Rgb {
        let white = self.contrast(WHITE);
        if white >= 3.5 || white >= self.contrast(INK) {
            WHITE
        } else {
            INK
        }
    }

    /// Nudge this color lighter or darker until it's readable as text on `background`.
    pub fn readable_on(self, background: Rgb) -> Rgb {
        let toward = if background.is_dark() { WHITE } else { BLACK };
        (0..=20)
            .map(|step| self.mix(toward, f64::from(step) * 0.05))
            .find(|c| c.contrast(background) >= 4.5)
            .unwrap_or(toward)
    }
}

/// A color ready to go in a stylesheet, plus what it turns out to be in light and dark mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Paint {
    pub css: String,
    pub light: Rgb,
    pub dark: Rgb,
}

impl Paint {
    pub fn fixed(c: Rgb) -> Paint {
        Paint {
            css: c.css(),
            light: c,
            dark: c,
        }
    }

    fn is_fixed(&self) -> bool {
        self.css.starts_with('#')
    }

    pub fn mix(&self, other: &Paint, amount: f64) -> Paint {
        let (light, dark) = (
            self.light.mix(other.light, amount),
            self.dark.mix(other.dark, amount),
        );
        if self.is_fixed() && other.is_fixed() {
            return Paint::fixed(light);
        }
        Paint {
            css: format!(
                "color-mix(in srgb,{} {}%,{})",
                other.css,
                round(amount * 100.0),
                self.css
            ),
            light,
            dark,
        }
    }

    /// The same color at `amount` strength, letting what's behind show through.
    pub fn fade(&self, amount: f64) -> Paint {
        if self.is_fixed() {
            return Paint::fixed(self.light.fade(amount));
        }
        Paint {
            css: format!(
                "color-mix(in srgb,{} {}%,transparent)",
                self.css,
                round(amount * 100.0)
            ),
            light: self.light.fade(amount),
            dark: self.dark.fade(amount),
        }
    }

    pub fn shade(&self, name: &str) -> Option<Paint> {
        let (white, black) = (Paint::fixed(WHITE), Paint::fixed(BLACK));
        Some(match name {
            "pale" => self.mix(&white, 0.9),
            "lighter" => self.mix(&white, 0.65),
            "light" => self.mix(&white, 0.35),
            "dark" => self.mix(&black, 0.3),
            "darker" => self.mix(&black, 0.6),
            "soft" => self.fade(0.14),
            _ => return None,
        })
    }
}

/// At most three decimals, without trailing zeros.
pub fn round(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0
}

pub fn named(name: &str) -> Option<Rgb> {
    PALETTE
        .iter()
        .find(|(n, _)| *n == name)
        .and_then(|(_, hex)| Rgb::hex(hex))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        assert_eq!(Rgb::hex("#abc").unwrap().css(), "#aabbcc");
        assert_eq!(Rgb::hex("#11223380").unwrap().css(), "#11223380");
        assert_eq!(Rgb::hex("#12"), None);
        assert_eq!(Rgb::hex("#ééa"), None);
    }

    #[test]
    fn every_palette_color_gets_readable_text() {
        for (name, _) in PALETTE {
            let c = named(name).unwrap();
            assert!(c.contrast(c.ink()) >= 3.5, "{name}");
            for background in [WHITE, BLACK, c] {
                let text = c.readable_on(background);
                assert!(text.contrast(background) >= 4.5, "{name} on {background:?}");
            }
        }
    }

    #[test]
    fn shades_of_theme_colors_stay_live() {
        let accent = Paint {
            css: "var(--accent)".into(),
            ..Paint::fixed(WHITE)
        };
        assert_eq!(
            accent.shade("soft").unwrap().css,
            "color-mix(in srgb,var(--accent) 14%,transparent)"
        );
        assert_eq!(Paint::fixed(BLACK).shade("light").unwrap().css, "#595959");
    }
}
