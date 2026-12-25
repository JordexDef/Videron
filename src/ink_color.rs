//! Colour picker values use a normalized hue wheel and packed 0xRRGGBB ink.

pub fn parse_hex(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn from_rgb(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes();
        let (r, g, b) = (r as f32, g as f32, b as f32);
        let max = r.max(g).max(b);
        let chroma = max - r.min(g).min(b);
        let v = max / 255.;
        if chroma == 0. {
            return Self { h: 0., s: 0., v };
        }
        let sector = if max == r {
            ((g - b) / chroma).rem_euclid(6.)
        } else if max == g {
            (b - r) / chroma + 2.
        } else {
            (r - g) / chroma + 4.
        };
        Self {
            h: sector / 6.,
            s: chroma / max,
            v,
        }
    }

    pub fn rgb(self) -> u32 {
        let sector = self.h.rem_euclid(1.) * 6.;
        let value = self.v.clamp(0., 1.);
        let chroma = value * self.s.clamp(0., 1.);
        let x = chroma * (1. - (sector % 2. - 1.).abs());
        let (r, g, b) = match sector as u8 {
            1 => (x, chroma, 0.),
            2 => (0., chroma, x),
            3 => (0., x, chroma),
            4 => (x, 0., chroma),
            5 => (chroma, 0., x),
            _ => (chroma, x, 0.),
        };
        let base = value - chroma;
        let channel = |c: f32| ((base + c) * 255.).round() as u8;
        u32::from_be_bytes([0, channel(r), channel(g), channel(b)])
    }
}
