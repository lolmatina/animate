//! Keyframe animations: tracks, targets and sampling.

use crate::{Color, CubicBezier, Ease, LoopMode, NodeId, NodeProp};

#[derive(Clone, Debug)]
pub struct Animation {
    pub id: String,
    pub name: String,
    /// Seconds.
    pub duration: f32,
    pub loop_mode: LoopMode,
    pub tracks: Vec<Track>,
}

/// What a track animates. Paint and stop indices are absolute indices into
/// [`crate::Artboard::paints`] and [`crate::Artboard::stops`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Node(NodeId, NodeProp),
    /// The color of a solid paint.
    PaintColor(u32),
    StrokeWidth(u32),
    StopColor(u32),
    StopOffset(u32),
}

/// One animated property. Keys are stored as parallel arrays.
#[derive(Clone, Debug)]
pub struct Track {
    pub target: Target,
    /// Seconds, non-decreasing. Two equal times make a jump.
    pub times: Vec<f32>,
    pub values: TrackValues,
    /// `eases[i]` shapes the segment from key `i` to key `i + 1`.
    pub eases: Vec<Ease>,
}

#[derive(Clone, Debug)]
pub enum TrackValues {
    Number(Vec<f32>),
    Color(Vec<Color>),
}

/// A sampled track value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Number(f32),
    Color(Color),
}

impl Track {
    /// Samples the track at `time`. `cursor` caches the current key between
    /// calls, so playback finds its segment in O(1).
    pub fn sample(&self, time: f32, cursor: &mut u32, curves: &[CubicBezier]) -> Value {
        let i = find_key(&self.times, time, cursor);
        let progress = match self.times.get(i + 1) {
            Some(&next) if time > self.times[i] => {
                let x = (time - self.times[i]) / (next - self.times[i]);
                match self.eases[i] {
                    Ease::Hold => 0.0,
                    Ease::Linear => x,
                    Ease::Cubic(curve) => curves[curve as usize].eval(x),
                }
            }
            // At or before key i, or after the last key: key i's value.
            _ => 0.0,
        };
        match &self.values {
            TrackValues::Number(v) if progress == 0.0 => Value::Number(v[i]),
            TrackValues::Number(v) => Value::Number(v[i] + (v[i + 1] - v[i]) * progress),
            TrackValues::Color(v) if progress == 0.0 => Value::Color(v[i]),
            TrackValues::Color(v) => Value::Color(v[i].lerp(v[i + 1], progress)),
        }
    }
}

/// Index of the key that starts the segment containing `time`: the last key
/// with `times[i] <= time`, or 0 before the first key. `times` is non-empty.
fn find_key(times: &[f32], time: f32, cursor: &mut u32) -> usize {
    let contains = |i: usize| times[i] <= time && times.get(i + 1).is_none_or(|&next| time < next);
    let c = *cursor as usize;
    let i = if c < times.len() && contains(c) {
        c
    } else if c + 1 < times.len() && contains(c + 1) {
        c + 1
    } else if c >= 1 && c - 1 < times.len() && contains(c - 1) {
        c - 1
    } else {
        times.partition_point(|&t| t <= time).saturating_sub(1)
    };
    *cursor = i as u32;
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(times: &[f32], values: &[f32], eases: &[Ease]) -> Track {
        Track {
            target: Target::PaintColor(0),
            times: times.to_vec(),
            values: TrackValues::Number(values.to_vec()),
            eases: eases.to_vec(),
        }
    }

    fn number(v: Value) -> f32 {
        match v {
            Value::Number(n) => n,
            Value::Color(_) => panic!("expected a number"),
        }
    }

    #[test]
    fn find_key_matches_binary_search_from_any_cursor() {
        let times = [0.0, 0.5, 0.5, 1.0, 2.0];
        for start in 0..times.len() as u32 + 2 {
            for step in 0..=25 {
                let t = step as f32 * 0.1 - 0.2;
                let mut cursor = start;
                let expected = times.partition_point(|&k| k <= t).saturating_sub(1);
                assert_eq!(
                    find_key(&times, t, &mut cursor),
                    expected,
                    "t={t} start={start}"
                );
                assert_eq!(cursor as usize, expected);
            }
        }
    }

    #[test]
    fn samples_linear_hold_and_ends() {
        let t = track(
            &[1.0, 2.0, 3.0],
            &[10.0, 20.0, 40.0],
            &[Ease::Linear, Ease::Hold, Ease::Linear],
        );
        let mut cursor = 0;
        let mut at = |time: f32| number(t.sample(time, &mut cursor, &[]));
        assert_eq!(at(0.0), 10.0); // before the first key
        assert_eq!(at(1.0), 10.0);
        assert_eq!(at(1.5), 15.0);
        assert_eq!(at(2.5), 20.0); // hold
        assert_eq!(at(3.0), 40.0);
        assert_eq!(at(9.0), 40.0); // after the last key
        assert_eq!(at(1.25), 12.5); // backwards
    }

    #[test]
    fn equal_times_jump() {
        let t = track(
            &[0.0, 1.0, 1.0, 2.0],
            &[0.0, 1.0, 5.0, 6.0],
            &[Ease::Linear; 4],
        );
        let mut cursor = 0;
        assert_eq!(number(t.sample(0.999_999, &mut cursor, &[])), 0.999_999);
        assert_eq!(number(t.sample(1.0, &mut cursor, &[])), 5.0);
        assert_eq!(number(t.sample(1.5, &mut cursor, &[])), 5.5);
    }

    #[test]
    fn samples_cubic_and_color() {
        let curves = [CubicBezier::new(0.42, 0.0, 1.0, 1.0)];
        let t = track(&[0.0, 1.0], &[0.0, 100.0], &[Ease::Cubic(0), Ease::Linear]);
        let mut cursor = 0;
        let eased = number(t.sample(0.5, &mut cursor, &curves));
        assert!((eased - 100.0 * curves[0].eval(0.5)).abs() < 1e-4);
        assert!(eased < 50.0); // ease-in is behind linear at the midpoint

        let colors = Track {
            target: Target::PaintColor(0),
            times: vec![0.0, 1.0],
            values: TrackValues::Color(vec![
                Color::rgba(0.0, 0.0, 0.0, 1.0),
                Color::rgba(1.0, 0.5, 0.0, 0.0),
            ]),
            eases: vec![Ease::Linear; 2],
        };
        assert_eq!(
            colors.sample(0.5, &mut cursor, &[]),
            Value::Color(Color::rgba(0.5, 0.25, 0.0, 0.5))
        );
    }
}
