/// A straight (non-premultiplied) RGBA color with components in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0.0, 0.0, 0.0, 0.0);

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Parses `#RRGGBB` or `#RRGGBBAA` (case-insensitive).
    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.strip_prefix('#')?;
        if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let channel =
            |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_or(0.0, |v| f32::from(v) / 255.0);
        let a = if hex.len() == 8 { channel(6) } else { 1.0 };
        Some(Self::rgba(channel(0), channel(2), channel(4), a))
    }

    /// Per-channel linear interpolation in straight-alpha sRGB.
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self::rgba(
            mix(self.r, to.r),
            mix(self.g, to.g),
            mix(self.b, to.b),
            mix(self.a, to.a),
        )
    }

    /// `hue` in degrees (wraps), `saturation` and `lightness` in `0.0..=1.0`.
    pub fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> Self {
        let h = hue.rem_euclid(360.0) / 60.0;
        let c = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = lightness - c / 2.0;
        Self::rgba(r + m, g + m, b + m, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Color, b: Color) -> bool {
        [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
            .iter()
            .all(|d| d.abs() < 1e-5)
    }

    #[test]
    fn hsl_primaries() {
        assert!(close(
            Color::from_hsl(0.0, 1.0, 0.5),
            Color::rgba(1.0, 0.0, 0.0, 1.0)
        ));
        assert!(close(
            Color::from_hsl(120.0, 1.0, 0.5),
            Color::rgba(0.0, 1.0, 0.0, 1.0)
        ));
        assert!(close(
            Color::from_hsl(240.0, 1.0, 0.5),
            Color::rgba(0.0, 0.0, 1.0, 1.0)
        ));
    }

    #[test]
    fn parses_hex() {
        assert_eq!(
            Color::from_hex("#FF0000"),
            Some(Color::rgba(1.0, 0.0, 0.0, 1.0))
        );
        assert_eq!(
            Color::from_hex("#00ff0000"),
            Some(Color::rgba(0.0, 1.0, 0.0, 0.0))
        );
        for bad in ["FF0000", "#FF00", "#FF00000", "#GG0000", "#+F0000", "#ÿÿÿ"] {
            assert_eq!(Color::from_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn lerp_is_per_channel() {
        let a = Color::rgba(0.0, 0.2, 1.0, 1.0);
        let b = Color::rgba(1.0, 0.4, 0.0, 0.0);
        assert!(close(a.lerp(b, 0.5), Color::rgba(0.5, 0.3, 0.5, 0.5)));
        assert_eq!(a.lerp(b, 0.0), a);
    }

    #[test]
    fn hsl_hue_wraps() {
        assert!(close(
            Color::from_hsl(-120.0, 1.0, 0.5),
            Color::from_hsl(240.0, 1.0, 0.5)
        ));
        assert!(close(
            Color::from_hsl(360.0, 1.0, 0.5),
            Color::from_hsl(0.0, 1.0, 0.5)
        ));
    }
}
