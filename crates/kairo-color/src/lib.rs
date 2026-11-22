//! Color conversions and text formats.
//!
//! Everything starts from an 8-bit sRGB value, because that is what a screen
//! capture gives us. Conversions follow the CSS Color 4 definitions; OKLCH
//! uses Björn Ottosson's OKLab matrices.

mod names;

use std::fmt;

use serde::{Deserialize, Serialize};

/// An 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// Hue in degrees [0, 360); other components in [0, 1].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl {
    pub h: f64,
    pub s: f64,
    pub l: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

/// Components in [0, 1].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cmyk {
    pub c: f64,
    pub m: f64,
    pub y: f64,
    pub k: f64,
}

/// Lightness in [0, 1], chroma unbounded (≈0.37 max for sRGB), hue in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#RRGGBB`, `RRGGBB`, `#RGB` or `RGB`, case-insensitive.
    pub fn parse_hex(text: &str) -> Option<Self> {
        let digits = text.trim().trim_start_matches('#');
        if !digits.is_ascii() {
            return None;
        }
        let channel = |s: &str| u8::from_str_radix(s, 16).ok();
        match digits.len() {
            6 => Some(Self::new(
                channel(&digits[0..2])?,
                channel(&digits[2..4])?,
                channel(&digits[4..6])?,
            )),
            3 => {
                let expand = |i: usize| channel(&digits[i..=i]).map(|v| v * 17);
                Some(Self::new(expand(0)?, expand(1)?, expand(2)?))
            }
            _ => None,
        }
    }

    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    fn unit(self) -> [f64; 3] {
        [self.r, self.g, self.b].map(|c| f64::from(c) / 255.0)
    }

    /// Hue shared by HSL and HSV, given unit channels.
    fn hue([r, g, b]: [f64; 3], max: f64, delta: f64) -> f64 {
        if delta == 0.0 {
            return 0.0;
        }
        let h = if max == r {
            ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        (h * 60.0).rem_euclid(360.0)
    }

    pub fn hsl(self) -> Hsl {
        let rgb = self.unit();
        let max = rgb.iter().copied().fold(0.0, f64::max);
        let min = rgb.iter().copied().fold(1.0, f64::min);
        let delta = max - min;
        let l = (max + min) / 2.0;
        let s = if delta == 0.0 {
            0.0
        } else {
            delta / (1.0 - (2.0 * l - 1.0).abs())
        };
        Hsl {
            h: Self::hue(rgb, max, delta),
            s,
            l,
        }
    }

    pub fn hsv(self) -> Hsv {
        let rgb = self.unit();
        let max = rgb.iter().copied().fold(0.0, f64::max);
        let min = rgb.iter().copied().fold(1.0, f64::min);
        let delta = max - min;
        let s = if max == 0.0 { 0.0 } else { delta / max };
        Hsv {
            h: Self::hue(rgb, max, delta),
            s,
            v: max,
        }
    }

    pub fn cmyk(self) -> Cmyk {
        let [r, g, b] = self.unit();
        let k = 1.0 - r.max(g).max(b);
        if k >= 1.0 {
            return Cmyk {
                c: 0.0,
                m: 0.0,
                y: 0.0,
                k: 1.0,
            };
        }
        let ink = |c: f64| (1.0 - c - k) / (1.0 - k);
        Cmyk {
            c: ink(r),
            m: ink(g),
            y: ink(b),
            k,
        }
    }

    /// Linear-light sRGB channels.
    fn linear(self) -> [f64; 3] {
        self.unit().map(|c| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    pub fn oklab(self) -> [f64; 3] {
        let [r, g, b] = self.linear();
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
        ]
    }

    pub fn oklch(self) -> Oklch {
        let [l, a, b] = self.oklab();
        let c = a.hypot(b);
        // Hue is meaningless for greys; report 0 rather than float noise.
        let h = if c < 1e-4 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        };
        Oklch { l, c, h }
    }

    /// WCAG relative luminance.
    pub fn luminance(self) -> f64 {
        let [r, g, b] = self.linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// WCAG contrast ratio, from 1 to 21.
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The closest CSS named color, measured in OKLab, and whether it is exact.
    pub fn nearest_name(self) -> (&'static str, bool) {
        let target = self.oklab();
        let distance = |rgb: Rgb| {
            let [l, a, b] = rgb.oklab();
            (l - target[0]).powi(2) + (a - target[1]).powi(2) + (b - target[2]).powi(2)
        };
        let (name, rgb) = names::CSS_NAMES
            .iter()
            .copied()
            .min_by(|(_, x), (_, y)| distance(*x).total_cmp(&distance(*y)))
            .expect("name table is not empty");
        (name, rgb == self)
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

/// The text formats a picked color can be copied as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    #[default]
    Hex,
    Rgb,
    Hsl,
    Hsv,
    Oklch,
    Cmyk,
    Name,
}

impl Format {
    pub const ALL: [Format; 7] = [
        Format::Hex,
        Format::Rgb,
        Format::Hsl,
        Format::Hsv,
        Format::Oklch,
        Format::Cmyk,
        Format::Name,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Format::Hex => "HEX",
            Format::Rgb => "RGB",
            Format::Hsl => "HSL",
            Format::Hsv => "HSV",
            Format::Oklch => "OKLCH",
            Format::Cmyk => "CMYK",
            Format::Name => "CSS name",
        }
    }

    /// The text to copy. CSS-capable formats use CSS syntax.
    pub fn format(self, color: Rgb) -> String {
        let pct = |v: f64| (v * 100.0).round();
        let deg = |v: f64| v.round().rem_euclid(360.0);
        match self {
            Format::Hex => color.hex(),
            Format::Rgb => format!("rgb({}, {}, {})", color.r, color.g, color.b),
            Format::Hsl => {
                let Hsl { h, s, l } = color.hsl();
                format!("hsl({}, {}%, {}%)", deg(h), pct(s), pct(l))
            }
            Format::Hsv => {
                let Hsv { h, s, v } = color.hsv();
                format!("hsv({}, {}%, {}%)", deg(h), pct(s), pct(v))
            }
            Format::Oklch => {
                let Oklch { l, c, h } = color.oklch();
                let c = (c * 1000.0).round() / 1000.0;
                let h = if c == 0.0 {
                    0.0
                } else {
                    (h * 10.0).round() / 10.0
                };
                format!("oklch({:.1}% {} {})", l * 100.0, c, h % 360.0)
            }
            Format::Cmyk => {
                let Cmyk { c, m, y, k } = color.cmyk();
                format!("cmyk({}%, {}%, {}%, {}%)", pct(c), pct(m), pct(y), pct(k))
            }
            Format::Name => color.nearest_name().0.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IRIS: Rgb = Rgb::new(0xA7, 0x8B, 0xFA);
    const RED: Rgb = Rgb::new(255, 0, 0);
    const WHITE: Rgb = Rgb::new(255, 255, 255);
    const BLACK: Rgb = Rgb::new(0, 0, 0);

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn parses_and_prints_hex() {
        assert_eq!(Rgb::parse_hex("#a78bfa"), Some(IRIS));
        assert_eq!(Rgb::parse_hex("A78BFA"), Some(IRIS));
        assert_eq!(Rgb::parse_hex("#f00"), Some(RED));
        assert_eq!(Rgb::parse_hex("#12345"), None);
        assert_eq!(Rgb::parse_hex("#gg0000"), None);
        assert_eq!(Rgb::parse_hex("#ééé"), None);
        assert_eq!(IRIS.hex(), "#A78BFA");
    }

    #[test]
    fn formats_iris() {
        assert_eq!(Format::Rgb.format(IRIS), "rgb(167, 139, 250)");
        assert_eq!(Format::Hsl.format(IRIS), "hsl(255, 92%, 76%)");
        assert_eq!(Format::Hsv.format(IRIS), "hsv(255, 44%, 98%)");
        assert_eq!(Format::Cmyk.format(IRIS), "cmyk(33%, 44%, 0%, 2%)");
    }

    #[test]
    fn formats_primaries_and_greys() {
        assert_eq!(Format::Hsl.format(RED), "hsl(0, 100%, 50%)");
        assert_eq!(Format::Hsl.format(BLACK), "hsl(0, 0%, 0%)");
        assert_eq!(Format::Cmyk.format(BLACK), "cmyk(0%, 0%, 0%, 100%)");
        assert_eq!(Format::Oklch.format(WHITE), "oklch(100.0% 0 0)");
        assert_eq!(Format::Oklch.format(BLACK), "oklch(0.0% 0 0)");
    }

    #[test]
    fn oklch_matches_reference_values() {
        // Reference: CSS Color 4 / Ottosson, sRGB red = oklch(62.796% 0.25768 29.2339).
        let Oklch { l, c, h } = RED.oklch();
        assert!(close(l, 0.627_96, 1e-4), "{l}");
        assert!(close(c, 0.257_68, 1e-4), "{c}");
        assert!(close(h, 29.2339, 1e-2), "{h}");
        assert_eq!(Format::Oklch.format(RED), "oklch(62.8% 0.258 29.2)");
    }

    #[test]
    fn hue_wraps_into_range() {
        // Magenta-ish red, where the raw hue formula goes negative.
        let h = Rgb::new(255, 0, 10).hsl().h;
        assert!((0.0..360.0).contains(&h), "{h}");
        // 359.76° rounds to 360°, which must print as 0°.
        assert_eq!(Format::Hsl.format(Rgb::new(255, 0, 1)), "hsl(0, 100%, 50%)");
    }

    #[test]
    fn contrast_ratios() {
        assert!(close(WHITE.contrast(BLACK), 21.0, 1e-9));
        assert!(close(IRIS.contrast(IRIS), 1.0, 1e-9));
        assert!(close(RED.contrast(WHITE), 3.998, 1e-3));
    }

    #[test]
    fn nearest_names() {
        assert_eq!(RED.nearest_name(), ("red", true));
        assert_eq!(
            Rgb::new(0x66, 0x33, 0x99).nearest_name(),
            ("rebeccapurple", true)
        );
        let (name, exact) = Rgb::new(254, 1, 2).nearest_name();
        assert_eq!((name, exact), ("red", false));
        assert_eq!(Format::Name.format(IRIS), IRIS.nearest_name().0);
    }
}
