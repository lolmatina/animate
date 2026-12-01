//! Placing an artboard on a drawing surface: fit and alignment.

use crate::Mat2D;

/// How an artboard is scaled to a surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// As large as possible while fully visible, keeping the aspect ratio.
    #[default]
    Contain,
    /// As small as possible while covering the surface, keeping the aspect
    /// ratio (the artboard is cropped).
    Cover,
    /// Stretched to the surface on both axes.
    Fill,
    /// Natural size: one artboard unit per CSS pixel.
    None,
}

impl Fit {
    /// Parses the runtime API names: `contain`, `cover`, `fill`, `none`.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "contain" => Self::Contain,
            "cover" => Self::Cover,
            "fill" => Self::Fill,
            "none" => Self::None,
            _ => return None,
        })
    }
}

/// Where the artboard sits in the space the fit leaves over (or which part
/// stays visible when it overflows). `x` and `y` run from -1 (left, top)
/// to 1 (right, bottom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alignment {
    pub x: f32,
    pub y: f32,
}

impl Default for Alignment {
    fn default() -> Self {
        Self::CENTER
    }
}

impl Alignment {
    pub const CENTER: Self = Self { x: 0.0, y: 0.0 };

    /// Parses the runtime API names: `topLeft`, `top`, `topRight`, `left`,
    /// `center`, `right`, `bottomLeft`, `bottom`, `bottomRight`.
    pub fn from_name(name: &str) -> Option<Self> {
        let (x, y) = match name {
            "topLeft" => (-1.0, -1.0),
            "top" => (0.0, -1.0),
            "topRight" => (1.0, -1.0),
            "left" => (-1.0, 0.0),
            "center" => (0.0, 0.0),
            "right" => (1.0, 0.0),
            "bottomLeft" => (-1.0, 1.0),
            "bottom" => (0.0, 1.0),
            "bottomRight" => (1.0, 1.0),
            _ => return None,
        };
        Some(Self { x, y })
    }
}

/// The transform from artboard coordinates to surface pixels for an
/// `artboard_size` artboard on a `surface_size` surface. `pixel_ratio` is
/// surface pixels per CSS pixel (`devicePixelRatio`); only [`Fit::None`]
/// uses it.
pub fn fit_transform(
    fit: Fit,
    alignment: Alignment,
    artboard_size: [f32; 2],
    surface_size: [f32; 2],
    pixel_ratio: f32,
) -> Mat2D {
    let [aw, ah] = artboard_size;
    let [w, h] = surface_size;
    let ratio = |surface: f32, artboard: f32| {
        if artboard > 0.0 {
            surface / artboard
        } else {
            1.0
        }
    };
    let (rx, ry) = (ratio(w, aw), ratio(h, ah));
    let (sx, sy) = match fit {
        Fit::Contain => (rx.min(ry), rx.min(ry)),
        Fit::Cover => (rx.max(ry), rx.max(ry)),
        Fit::Fill => (rx, ry),
        Fit::None => (pixel_ratio, pixel_ratio),
    };
    let dx = (w - aw * sx) * (alignment.x + 1.0) / 2.0;
    let dy = (h - ah * sy) * (alignment.y + 1.0) / 2.0;
    Mat2D::translate(dx, dy) * Mat2D::scale(sx, sy)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the artboard's corners land: (x0, y0, x1, y1).
    fn placed(fit: Fit, align: &str, artboard: [f32; 2], surface: [f32; 2]) -> [f32; 4] {
        let m = fit_transform(
            fit,
            Alignment::from_name(align).unwrap(),
            artboard,
            surface,
            2.0,
        );
        let (x0, y0) = m.transform_point(0.0, 0.0);
        let (x1, y1) = m.transform_point(artboard[0], artboard[1]);
        [x0, y0, x1, y1]
    }

    #[test]
    fn contain_letterboxes_by_alignment() {
        // 100x50 into 400x400: scale 4, 200 px of free height.
        assert_eq!(
            placed(Fit::Contain, "center", [100.0, 50.0], [400.0, 400.0]),
            [0.0, 100.0, 400.0, 300.0]
        );
        assert_eq!(
            placed(Fit::Contain, "top", [100.0, 50.0], [400.0, 400.0]),
            [0.0, 0.0, 400.0, 200.0]
        );
        assert_eq!(
            placed(Fit::Contain, "bottomRight", [100.0, 50.0], [400.0, 400.0]),
            [0.0, 200.0, 400.0, 400.0]
        );
    }

    #[test]
    fn cover_crops_by_alignment() {
        // 100x50 into 400x400: scale 8, 800x400, 400 px of overflow.
        assert_eq!(
            placed(Fit::Cover, "center", [100.0, 50.0], [400.0, 400.0]),
            [-200.0, 0.0, 600.0, 400.0]
        );
        assert_eq!(
            placed(Fit::Cover, "left", [100.0, 50.0], [400.0, 400.0]),
            [0.0, 0.0, 800.0, 400.0]
        );
    }

    #[test]
    fn fill_stretches() {
        assert_eq!(
            placed(Fit::Fill, "topLeft", [100.0, 50.0], [400.0, 400.0]),
            [0.0, 0.0, 400.0, 400.0]
        );
    }

    #[test]
    fn none_uses_one_unit_per_css_pixel() {
        // Pixel ratio 2: 100x50 artboard is 200x100 device pixels.
        assert_eq!(
            placed(Fit::None, "center", [100.0, 50.0], [400.0, 400.0]),
            [100.0, 150.0, 300.0, 250.0]
        );
    }

    #[test]
    fn empty_artboard_does_not_divide_by_zero() {
        let m = fit_transform(
            Fit::Contain,
            Alignment::CENTER,
            [0.0, 0.0],
            [10.0, 10.0],
            1.0,
        );
        assert!([m.a, m.b, m.c, m.d, m.e, m.f].iter().all(|v| v.is_finite()));
    }

    #[test]
    fn parses_names() {
        assert_eq!(Fit::from_name("cover"), Some(Fit::Cover));
        assert_eq!(Fit::from_name("Cover"), None);
        assert_eq!(
            Alignment::from_name("bottomLeft"),
            Some(Alignment { x: -1.0, y: 1.0 })
        );
        assert_eq!(Alignment::from_name("middle"), None);
    }
}
