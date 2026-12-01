//! Keyframe easing.
//!
//! Cubic Bézier curves use the CSS `cubic-bezier(x1, y1, x2, y2)` model: the
//! curve runs from (0, 0) to (1, 1), `x` is normalized time and `y` is eased
//! progress. Evaluating it means solving `x(s) = x` for the curve parameter
//! `s`, then returning `y(s)`.
//!
//! The solver is the one browsers use: a small table of `x(s)` samples, built
//! once per curve, gives an initial guess, and a few Newton-Raphson steps
//! refine it. Bisection takes over when the slope is too flat for Newton to
//! converge.

const SAMPLES: usize = 11;
const SAMPLE_STEP: f32 = 1.0 / (SAMPLES - 1) as f32;
const NEWTON_ITERATIONS: usize = 4;
const NEWTON_MIN_SLOPE: f32 = 0.001;
const NEWTON_TOLERANCE: f32 = 1e-6;
const BISECTION_PRECISION: f32 = 1e-7;
const BISECTION_MAX_ITERATIONS: usize = 24;

/// How a keyframe segment moves from its start value to its end value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    /// Keep the start value until the next key.
    Hold,
    Linear,
    /// Index into [`crate::Artboard::curves`].
    Cubic(u32),
}

/// A cubic Bézier easing curve with its precomputed sample table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    samples: [f32; SAMPLES],
}

impl CubicBezier {
    /// `x1` and `x2` must be in `0.0..=1.0` (the loader checks this), which
    /// keeps `x(s)` monotonic so every `x` has exactly one solution.
    pub fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        let mut samples = [0.0; SAMPLES];
        for (i, sample) in samples.iter_mut().enumerate() {
            *sample = bezier(i as f32 * SAMPLE_STEP, x1, x2);
        }
        Self {
            x1,
            y1,
            x2,
            y2,
            samples,
        }
    }

    pub fn control_points(&self) -> [f32; 4] {
        [self.x1, self.y1, self.x2, self.y2]
    }

    /// Eased progress for normalized time `x`. Can leave `0..1` when `y1` or
    /// `y2` do (overshoot).
    pub fn eval(&self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        if self.x1 == self.y1 && self.x2 == self.y2 {
            return x;
        }
        bezier(self.solve(x), self.y1, self.y2)
    }

    /// Finds `s` with `x(s) = x`.
    fn solve(&self, x: f32) -> f32 {
        // Last sample interval whose start is <= x.
        let mut i = 0;
        while i < SAMPLES - 2 && self.samples[i + 1] <= x {
            i += 1;
        }
        let start = i as f32 * SAMPLE_STEP;
        let span = self.samples[i + 1] - self.samples[i];
        let guess = if span > 0.0 {
            start + (x - self.samples[i]) / span * SAMPLE_STEP
        } else {
            start
        };

        if bezier_slope(guess, self.x1, self.x2) >= NEWTON_MIN_SLOPE {
            let s = self.newton(x, guess);
            // Newton converges slowly next to a point where x'(s) = 0 (for
            // example x1 = 1, x2 = 0). Fall back when it has not converged.
            if (bezier(s, self.x1, self.x2) - x).abs() <= NEWTON_TOLERANCE {
                return s;
            }
        }
        // x(s) is monotonic and the samples bracket x, so the root is in here.
        self.bisect(x, start, start + SAMPLE_STEP)
    }

    fn newton(&self, x: f32, mut s: f32) -> f32 {
        for _ in 0..NEWTON_ITERATIONS {
            let slope = bezier_slope(s, self.x1, self.x2);
            if slope == 0.0 {
                break;
            }
            s -= (bezier(s, self.x1, self.x2) - x) / slope;
        }
        s.clamp(0.0, 1.0)
    }

    fn bisect(&self, x: f32, mut lo: f32, mut hi: f32) -> f32 {
        let mut s = (lo + hi) / 2.0;
        for _ in 0..BISECTION_MAX_ITERATIONS {
            let delta = bezier(s, self.x1, self.x2) - x;
            if delta.abs() <= BISECTION_PRECISION {
                break;
            }
            if delta > 0.0 {
                hi = s;
            } else {
                lo = s;
            }
            s = (lo + hi) / 2.0;
        }
        s
    }
}

/// One coordinate of the curve at parameter `s`, with endpoints 0 and 1 and
/// control values `p1`, `p2`, in Horner form.
fn bezier(s: f32, p1: f32, p2: f32) -> f32 {
    let (a, b, c) = coefficients(p1, p2);
    ((a * s + b) * s + c) * s
}

fn bezier_slope(s: f32, p1: f32, p2: f32) -> f32 {
    let (a, b, c) = coefficients(p1, p2);
    (3.0 * a * s + 2.0 * b) * s + c
}

fn coefficients(p1: f32, p2: f32) -> (f32, f32, f32) {
    (1.0 - 3.0 * p2 + 3.0 * p1, 3.0 * p2 - 6.0 * p1, 3.0 * p1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference solution in f64 with plain bisection.
    fn reference(curve: [f64; 4], x: f64) -> f64 {
        let at = |s: f64, p1: f64, p2: f64| {
            let u = 1.0 - s;
            3.0 * u * u * s * p1 + 3.0 * u * s * s * p2 + s * s * s
        };
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..100 {
            let mid = (lo + hi) / 2.0;
            if at(mid, curve[0], curve[2]) < x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        at((lo + hi) / 2.0, curve[1], curve[3])
    }

    const CURVES: [[f32; 4]; 7] = [
        [0.25, 0.1, 0.25, 1.0], // CSS ease
        [0.42, 0.0, 1.0, 1.0],  // ease-in
        [0.0, 0.0, 0.58, 1.0],  // ease-out
        [0.4, 0.0, 0.2, 1.0],   // material standard
        [0.9, 0.0, 0.1, 1.0],   // very steep middle
        [0.3, -0.5, 0.7, 1.6],  // overshoot both ways
        [1.0, 0.0, 0.0, 1.0],   // x'(s) = 0 at s = 0.5
    ];

    #[test]
    fn matches_reference() {
        for curve in CURVES {
            let bezier = CubicBezier::new(curve[0], curve[1], curve[2], curve[3]);
            let curve64 = curve.map(f64::from);
            // [1, 0, 0, 1] has a vertical tangent at x = 0.5 (y grows like the
            // cube root of x - 0.5), so f32 rounding in x(s) of ~6e-8 becomes
            // ~3e-3 of uncertainty in s. Every other curve is far tighter.
            let tolerance = if curve == [1.0, 0.0, 0.0, 1.0] {
                1e-2
            } else {
                1e-4
            };
            for i in 0..=1000 {
                let x = i as f32 / 1000.0;
                let got = f64::from(bezier.eval(x));
                let want = reference(curve64, f64::from(x));
                assert!(
                    (got - want).abs() < tolerance,
                    "curve {curve:?} at x={x}: got {got}, want {want}"
                );
            }
        }
    }

    #[test]
    fn typical_curves_are_precise() {
        for curve in &CURVES[..4] {
            let bezier = CubicBezier::new(curve[0], curve[1], curve[2], curve[3]);
            let curve64 = curve.map(f64::from);
            for i in 0..=200 {
                let x = i as f32 / 200.0;
                let error = (f64::from(bezier.eval(x)) - reference(curve64, f64::from(x))).abs();
                assert!(error < 1e-5, "curve {curve:?} at x={x}: error {error}");
            }
        }
    }

    #[test]
    fn endpoints_are_exact() {
        for curve in CURVES {
            let bezier = CubicBezier::new(curve[0], curve[1], curve[2], curve[3]);
            assert_eq!(bezier.eval(0.0), 0.0);
            assert_eq!(bezier.eval(1.0), 1.0);
            assert_eq!(bezier.eval(-0.5), 0.0);
            assert_eq!(bezier.eval(1.5), 1.0);
        }
    }

    #[test]
    fn linear_curve_is_identity() {
        let bezier = CubicBezier::new(0.3, 0.3, 0.8, 0.8);
        for i in 0..=10 {
            let x = i as f32 / 10.0;
            assert_eq!(bezier.eval(x), x);
        }
    }

    #[test]
    fn overshoot_leaves_unit_range() {
        let bezier = CubicBezier::new(0.3, -0.5, 0.7, 1.6);
        assert!(bezier.eval(0.1) < 0.0);
        assert!(bezier.eval(0.9) > 1.0);
    }
}
