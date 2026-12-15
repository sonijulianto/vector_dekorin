use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const RED: Self = Self::rgb(229, 57, 53);
    pub const BLUE: Self = Self::rgb(30, 136, 229);
    pub const YELLOW: Self = Self::rgb(253, 216, 53);
    pub const GREEN: Self = Self::rgb(67, 160, 71);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    /// Converts CMYK (each 0.0..=1.0) to sRGB Color.
    pub fn from_cmyk(c: f32, m: f32, y: f32, k: f32) -> Self {
        let c = c.clamp(0.0, 1.0);
        let m = m.clamp(0.0, 1.0);
        let y = y.clamp(0.0, 1.0);
        let k = k.clamp(0.0, 1.0);
        let r = (255.0 * (1.0 - c) * (1.0 - k)).round() as u8;
        let g = (255.0 * (1.0 - m) * (1.0 - k)).round() as u8;
        let b = (255.0 * (1.0 - y) * (1.0 - k)).round() as u8;
        Self::rgb(r, g, b)
    }

    /// Converts sRGB Color to CMYK (each 0.0..=1.0).
    pub fn to_cmyk(self) -> (f32, f32, f32, f32) {
        let r = self.r as f32 / 255.0;
        let g = self.g as f32 / 255.0;
        let b = self.b as f32 / 255.0;
        let k = 1.0 - r.max(g).max(b);
        if (1.0 - k).abs() < 1e-5 {
            return (0.0, 0.0, 0.0, 1.0);
        }
        let c = (1.0 - r - k) / (1.0 - k);
        let m = (1.0 - g - k) / (1.0 - k);
        let y = (1.0 - b - k) / (1.0 - k);
        (c.clamp(0.0, 1.0), m.clamp(0.0, 1.0), y.clamp(0.0, 1.0), k.clamp(0.0, 1.0))
    }
}

/// Default CorelDRAW-inspired CMYK print palette swatches.
pub fn cmyk_palette() -> Vec<(&'static str, Color)> {
    vec![
        ("CMYK Black (0/0/0/100)", Color::from_cmyk(0.0, 0.0, 0.0, 1.0)),
        ("Rich Black (40/30/30/100)", Color::from_cmyk(0.4, 0.3, 0.3, 1.0)),
        ("80% K", Color::from_cmyk(0.0, 0.0, 0.0, 0.8)),
        ("60% K", Color::from_cmyk(0.0, 0.0, 0.0, 0.6)),
        ("40% K", Color::from_cmyk(0.0, 0.0, 0.0, 0.4)),
        ("20% K", Color::from_cmyk(0.0, 0.0, 0.0, 0.2)),
        ("White (0/0/0/0)", Color::from_cmyk(0.0, 0.0, 0.0, 0.0)),
        ("Cyan (100/0/0/0)", Color::from_cmyk(1.0, 0.0, 0.0, 0.0)),
        ("Magenta (0/100/0/0)", Color::from_cmyk(0.0, 1.0, 0.0, 0.0)),
        ("Yellow (0/0/100/0)", Color::from_cmyk(0.0, 0.0, 1.0, 0.0)),
        ("Process Red (0/100/100/0)", Color::from_cmyk(0.0, 1.0, 1.0, 0.0)),
        ("Process Green (100/0/100/0)", Color::from_cmyk(1.0, 0.0, 1.0, 0.0)),
        ("Process Blue (100/100/0/0)", Color::from_cmyk(1.0, 1.0, 0.0, 0.0)),
        ("Orange (0/60/100/0)", Color::from_cmyk(0.0, 0.6, 1.0, 0.0)),
        ("Navy (100/80/0/40)", Color::from_cmyk(1.0, 0.8, 0.0, 0.4)),
        ("Burgundy (20/100/80/30)", Color::from_cmyk(0.2, 1.0, 0.8, 0.3)),
    ]
}

/// Default CorelDRAW-inspired color palette swatches.
pub fn default_palette() -> Vec<(&'static str, Color)> {
    vec![
        ("Black", Color::rgb(0, 0, 0)),
        ("90% Black", Color::rgb(51, 51, 51)),
        ("70% Black", Color::rgb(102, 102, 102)),
        ("50% Black", Color::rgb(136, 136, 136)),
        ("30% Black", Color::rgb(179, 179, 179)),
        ("10% Black", Color::rgb(230, 230, 230)),
        ("White", Color::rgb(255, 255, 255)),
        ("Cyan", Color::rgb(0, 174, 239)),
        ("Magenta", Color::rgb(236, 0, 140)),
        ("Yellow", Color::rgb(255, 242, 0)),
        ("Red", Color::rgb(237, 28, 36)),
        ("Orange", Color::rgb(247, 148, 29)),
        ("Green", Color::rgb(0, 166, 81)),
        ("Teal", Color::rgb(0, 169, 157)),
        ("Blue", Color::rgb(46, 49, 146)),
        ("Purple", Color::rgb(146, 39, 143)),
        ("Pink", Color::rgb(244, 154, 193)),
        ("Brown", Color::rgb(140, 98, 57)),
        ("Dark Red", Color::rgb(158, 11, 15)),
        ("Dark Blue", Color::rgb(0, 52, 113)),
        ("Forest Green", Color::rgb(0, 88, 38)),
        ("Gold", Color::rgb(255, 194, 14)),
    ]
}

/// Parses a standard GIMP / Inkscape / Corel `.gpl` color palette file into `(name, Color)` entries.
pub fn parse_gpl_palette(gpl_text: &str) -> Vec<(String, Color)> {
    let mut out = Vec::new();
    for line in gpl_text.lines() {
        let t = line.trim();
        if t.is_empty()
            || t.starts_with('#')
            || t.starts_with("GIMP")
            || t.starts_with("Name:")
            || t.starts_with("Columns:")
        {
            continue;
        }
        let mut parts = t.split_whitespace();
        let (Some(rs), Some(gs), Some(bs)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if let (Ok(r), Ok(g), Ok(b)) = (rs.parse::<u8>(), gs.parse::<u8>(), bs.parse::<u8>()) {
            let rest: Vec<&str> = parts.collect();
            let name = if rest.is_empty() {
                Color::rgb(r, g, b).to_hex()
            } else {
                rest.join(" ")
            };
            out.push((name, Color::rgb(r, g, b)));
        }
    }
    out
}
