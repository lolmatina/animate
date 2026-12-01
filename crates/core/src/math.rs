use std::ops::Mul;

/// A 2D affine transform.
///
/// Maps a point `(x, y)` to `(a*x + c*y + e, b*x + d*y + f)`, the same
/// layout as SVG/Canvas2D `matrix(a, b, c, d, e, f)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat2D {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Mat2D {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub const fn translate(x: f32, y: f32) -> Self {
        Self {
            e: x,
            f: y,
            ..Self::IDENTITY
        }
    }

    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }

    /// Rotation by `radians`. Positive angles rotate clockwise in a y-down
    /// coordinate system (screen space).
    pub fn rotate(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }

    /// The node transform `T(x, y) · R(rotation) · S(sx, sy) · T(-ox, -oy)`,
    /// computed directly. Rotation and scale happen around the origin point
    /// `(ox, oy)`, which ends up at `(x, y)`.
    #[allow(clippy::too_many_arguments)]
    pub fn compose(x: f32, y: f32, radians: f32, sx: f32, sy: f32, ox: f32, oy: f32) -> Self {
        let (sin, cos) = radians.sin_cos();
        let (a, b, c, d) = (cos * sx, sin * sx, -sin * sy, cos * sy);
        Self {
            a,
            b,
            c,
            d,
            e: x - (a * ox + c * oy),
            f: y - (b * ox + d * oy),
        }
    }

    pub fn transform_point(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// The inverse transform, or `None` when the matrix collapses the plane
    /// (or is not finite).
    pub fn invert(self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let inv = 1.0 / det;
        let (a, b, c, d) = (self.d * inv, -self.b * inv, -self.c * inv, self.a * inv);
        Some(Self {
            a,
            b,
            c,
            d,
            e: -(a * self.e + c * self.f),
            f: -(b * self.e + d * self.f),
        })
    }

    /// Column-major 3x3 matrix, ready for a GLSL `mat3` uniform.
    pub fn to_mat3(self) -> [f32; 9] {
        [
            self.a, self.b, 0.0, //
            self.c, self.d, 0.0, //
            self.e, self.f, 1.0,
        ]
    }
}

impl Default for Mat2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// `lhs * rhs` applies `rhs` first, then `lhs`.
impl Mul for Mat2D {
    type Output = Self;

    fn mul(self, r: Self) -> Self {
        Self {
            a: self.a * r.a + self.c * r.b,
            b: self.b * r.a + self.d * r.b,
            c: self.a * r.c + self.c * r.d,
            d: self.b * r.c + self.d * r.d,
            e: self.a * r.e + self.c * r.f + self.e,
            f: self.b * r.e + self.d * r.f + self.f,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn close(p: (f32, f32), q: (f32, f32)) -> bool {
        (p.0 - q.0).abs() < 1e-5 && (p.1 - q.1).abs() < 1e-5
    }

    #[test]
    fn identity_is_neutral() {
        let m = Mat2D::translate(3.0, 4.0) * Mat2D::rotate(0.7);
        assert_eq!(m * Mat2D::IDENTITY, m);
        assert_eq!(Mat2D::IDENTITY * m, m);
    }

    #[test]
    fn multiplication_applies_rhs_first() {
        // Scale then translate: (1, 1) -> (2, 2) -> (12, 2)
        let m = Mat2D::translate(10.0, 0.0) * Mat2D::scale(2.0, 2.0);
        assert!(close(m.transform_point(1.0, 1.0), (12.0, 2.0)));
    }

    #[test]
    fn rotate_quarter_turn() {
        let m = Mat2D::rotate(FRAC_PI_2);
        assert!(close(m.transform_point(1.0, 0.0), (0.0, 1.0)));
    }

    #[test]
    fn compose_matches_product() {
        let (x, y, r, sx, sy, ox, oy) = (10.0, -4.0, 0.6, 2.0, -0.5, 3.0, 7.0);
        let expected = Mat2D::translate(x, y)
            * Mat2D::rotate(r)
            * Mat2D::scale(sx, sy)
            * Mat2D::translate(-ox, -oy);
        let m = Mat2D::compose(x, y, r, sx, sy, ox, oy);
        for (px, py) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (-3.0, 5.0)] {
            assert!(close(
                m.transform_point(px, py),
                expected.transform_point(px, py)
            ));
        }
        // The origin point lands on (x, y).
        assert!(close(m.transform_point(ox, oy), (x, y)));
    }

    #[test]
    fn invert_undoes_the_transform() {
        let m = Mat2D::compose(10.0, -4.0, 0.6, 2.0, -0.5, 3.0, 7.0);
        let inv = m.invert().unwrap();
        for (px, py) in [(0.0, 0.0), (1.0, 2.0), (-3.0, 5.0)] {
            let (x, y) = m.transform_point(px, py);
            assert!(close(inv.transform_point(x, y), (px, py)));
        }
        assert_eq!(Mat2D::scale(0.0, 1.0).invert(), None);
    }

    #[test]
    fn mat3_is_column_major() {
        let m = Mat2D::translate(5.0, 6.0);
        assert_eq!(m.to_mat3(), [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 5.0, 6.0, 1.0]);
    }
}
