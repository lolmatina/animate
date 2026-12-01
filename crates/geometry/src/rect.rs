use animate_core::Mat2D;

/// An axis-aligned rectangle, `min` inclusive and `max` exclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Rect {
    pub const fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self {
            min: [x0, y0],
            max: [x1, y1],
        }
    }

    pub fn width(&self) -> f32 {
        self.max[0] - self.min[0]
    }

    pub fn height(&self) -> f32 {
        self.max[1] - self.min[1]
    }

    /// True when `p` is inside or on the border.
    pub fn contains(&self, p: [f32; 2]) -> bool {
        (self.min[0]..=self.max[0]).contains(&p[0]) && (self.min[1]..=self.max[1]).contains(&p[1])
    }

    /// True when the rectangle covers no area.
    pub fn is_empty(&self) -> bool {
        !(self.max[0] > self.min[0] && self.max[1] > self.min[1])
    }

    /// The smallest rectangle containing all `points`, or `None` when empty.
    pub fn from_points(points: impl IntoIterator<Item = [f32; 2]>) -> Option<Self> {
        let mut points = points.into_iter();
        let [x, y] = points.next()?;
        let mut rect = Self::new(x, y, x, y);
        for [x, y] in points {
            rect.min = [rect.min[0].min(x), rect.min[1].min(y)];
            rect.max = [rect.max[0].max(x), rect.max[1].max(y)];
        }
        Some(rect)
    }

    pub fn union(&self, other: &Self) -> Self {
        Self::new(
            self.min[0].min(other.min[0]),
            self.min[1].min(other.min[1]),
            self.max[0].max(other.max[0]),
            self.max[1].max(other.max[1]),
        )
    }

    /// Overlap of both rectangles. May be empty.
    pub fn intersect(&self, other: &Self) -> Self {
        Self::new(
            self.min[0].max(other.min[0]),
            self.min[1].max(other.min[1]),
            self.max[0].min(other.max[0]),
            self.max[1].min(other.max[1]),
        )
    }

    /// Grows the rectangle by `d` on every side.
    pub fn outset(&self, d: f32) -> Self {
        Self::new(
            self.min[0] - d,
            self.min[1] - d,
            self.max[0] + d,
            self.max[1] + d,
        )
    }

    /// Bounding box of the four transformed corners.
    pub fn transform(&self, m: &Mat2D) -> Self {
        let corners = [
            [self.min[0], self.min[1]],
            [self.max[0], self.min[1]],
            [self.min[0], self.max[1]],
            [self.max[0], self.max[1]],
        ];
        Self::from_points(corners.map(|[x, y]| {
            let (x, y) = m.transform_point(x, y);
            [x, y]
        }))
        .unwrap_or(*self)
    }

    /// Expands to whole pixels.
    pub fn round_out(&self) -> Self {
        Self::new(
            self.min[0].floor(),
            self.min[1].floor(),
            self.max[0].ceil(),
            self.max[1].ceil(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_rotated_square() {
        let r = Rect::new(-1.0, -1.0, 1.0, 1.0);
        let t = r.transform(&Mat2D::rotate(std::f32::consts::FRAC_PI_4));
        let s = std::f32::consts::SQRT_2;
        assert!((t.min[0] + s).abs() < 1e-5 && (t.max[1] - s).abs() < 1e-5);
    }

    #[test]
    fn intersect_and_empty() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 5.0, 20.0, 20.0);
        assert_eq!(a.intersect(&b), Rect::new(5.0, 5.0, 10.0, 10.0));
        assert!(a.intersect(&Rect::new(11.0, 0.0, 12.0, 1.0)).is_empty());
        assert_eq!(a.union(&b), Rect::new(0.0, 0.0, 20.0, 20.0));
    }

    #[test]
    fn round_out_covers_partial_pixels() {
        let r = Rect::new(0.5, -0.2, 2.1, 3.0).round_out();
        assert_eq!(r, Rect::new(0.0, -1.0, 3.0, 3.0));
    }
}
