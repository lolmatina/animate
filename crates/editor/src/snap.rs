//! Snapping (`docs/design/phase-2-editor.md`, milestone 5 plan): to guides,
//! artboard and object edges and centers, points (vertices, box corners and
//! centers), and whole units.
//!
//! A [`Snapper`] is built when a drag starts. Object boxes go into an `rstar`
//! R-tree and each query only looks at the boxes in the viewport, so
//! off-screen objects never snap. Points go into a second R-tree for
//! nearest-point queries. All values are canvas coordinates.

use animate_geometry::Rect;
use rstar::{
    AABB, RTree,
    primitives::{GeomWithData, Rectangle},
};

/// Snapping switches (per browser, set by the host).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapSettings {
    /// Round to whole units of the artboard.
    pub pixels: bool,
    /// Snap to objects, artboards and guides.
    pub objects: bool,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            pixels: true,
            objects: true,
        }
    }
}

/// How close (CSS px) a value must come to snap.
pub const SNAP_DISTANCE: f32 = 6.0;

/// What a snap shows in the overlay, in canvas coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnapMark {
    Line([f32; 2], [f32; 2]),
    Point([f32; 2]),
}

/// A guide as a snap target: `value` on `axis` (0: a vertical line at some
/// x), drawn across `span` on the other axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideLine {
    pub axis: usize,
    pub value: f32,
    pub span: [f32; 2],
}

/// Candidate kinds, in priority order at equal distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Guide,
    Edge,
    Center,
}

struct Candidate {
    value: f32,
    kind: Kind,
    span: [f32; 2],
}

pub struct Snapper {
    boxes: RTree<GeomWithData<Rectangle<[f32; 2]>, usize>>,
    rects: Vec<Rect>,
    guides: Vec<GuideLine>,
    points: RTree<[f32; 2]>,
    /// Canvas units.
    threshold: f32,
    view: Rect,
    settings: SnapSettings,
    /// The whole-unit grid's origin (the artboard's top-left).
    origin: [f32; 2],
}

impl Snapper {
    /// `zoom` converts the threshold to canvas units; `view` is the visible
    /// part of the canvas.
    pub fn new(
        rects: Vec<Rect>,
        guides: Vec<GuideLine>,
        mut points: Vec<[f32; 2]>,
        settings: SnapSettings,
        zoom: f32,
        view: Rect,
        origin: [f32; 2],
    ) -> Self {
        if settings.objects {
            for r in &rects {
                let c = [(r.min[0] + r.max[0]) / 2.0, (r.min[1] + r.max[1]) / 2.0];
                points.extend([r.min, [r.max[0], r.min[1]], r.max, [r.min[0], r.max[1]], c]);
            }
        } else {
            points.clear();
        }
        let boxes = rects
            .iter()
            .enumerate()
            .map(|(i, r)| GeomWithData::new(Rectangle::from_corners(r.min, r.max), i))
            .collect();
        Self {
            boxes: RTree::bulk_load(boxes),
            rects,
            guides,
            points: RTree::bulk_load(points),
            threshold: SNAP_DISTANCE / zoom.max(1e-6),
            view,
            settings,
            origin,
        }
    }

    /// Sets the whole-unit grid's origin (an artboard's top-left).
    pub fn set_origin(&mut self, origin: [f32; 2]) {
        self.origin = origin;
    }

    /// Removes a guide from the targets (the one being moved).
    pub fn drop_guide(&mut self, axis: usize, value: f32) {
        if let Some(i) = self
            .guides
            .iter()
            .position(|g| g.axis == axis && (g.value - value).abs() < 1e-4)
        {
            self.guides.remove(i);
        }
    }

    fn candidates(&self, axis: usize) -> Vec<Candidate> {
        if !self.settings.objects {
            return Vec::new();
        }
        let other = 1 - axis;
        let mut out: Vec<Candidate> = self
            .guides
            .iter()
            .filter(|g| g.axis == axis)
            .map(|g| Candidate {
                value: g.value,
                kind: Kind::Guide,
                span: g.span,
            })
            .collect();
        let view = AABB::from_corners(self.view.min, self.view.max);
        for b in self.boxes.locate_in_envelope_intersecting(view) {
            let r = &self.rects[b.data];
            let span = [r.min[other], r.max[other]];
            let center = (r.min[axis] + r.max[axis]) / 2.0;
            out.extend(
                [
                    (r.min[axis], Kind::Edge),
                    (center, Kind::Center),
                    (r.max[axis], Kind::Edge),
                ]
                .map(|(value, kind)| Candidate { value, kind, span }),
            );
        }
        out
    }

    /// Snaps values that move together on one axis (0: x). `span` is the
    /// moving thing's extent on the other axis, for the snap line. Returns
    /// the offset to add and the marks to show.
    fn snap_axis(&self, axis: usize, moving: &[f32], span: [f32; 2]) -> Option<(f32, SnapMark)> {
        let candidates = self.candidates(axis);
        let mut best: Option<(f32, Kind, f32)> = None;
        for &v in moving {
            for c in &candidates {
                let d = c.value - v;
                if d.abs() > self.threshold {
                    continue;
                }
                let better = best.is_none_or(|(bd, bk, _)| {
                    let (a, b) = (d.abs(), bd.abs());
                    a < b - 1e-4 || ((a - b).abs() <= 1e-4 && c.kind < bk)
                });
                if better {
                    best = Some((d, c.kind, c.value));
                }
            }
        }
        let (offset, _, value) = best?;
        // The line spans the moving thing and every target on that value.
        let mut lo = span[0];
        let mut hi = span[1];
        for c in candidates.iter().filter(|c| (c.value - value).abs() < 1e-3) {
            lo = lo.min(c.span[0]);
            hi = hi.max(c.span[1]);
        }
        let mark = if axis == 0 {
            SnapMark::Line([value, lo], [value, hi])
        } else {
            SnapMark::Line([lo, value], [hi, value])
        };
        Some((offset, mark))
    }

    fn round(&self, axis: usize, v: f32) -> f32 {
        if self.settings.pixels {
            (v - self.origin[axis]).round() + self.origin[axis]
        } else {
            v
        }
    }

    /// Snaps a moving box (its edges and centers), then rounds its top-left
    /// on axes that did not snap. Returns the offset to add.
    pub fn snap_box(&self, b: &Rect, marks: &mut Vec<SnapMark>) -> [f32; 2] {
        let mut offset = [0.0; 2];
        for axis in 0..2 {
            let other = 1 - axis;
            let values = [b.min[axis], (b.min[axis] + b.max[axis]) / 2.0, b.max[axis]];
            match self.snap_axis(axis, &values, [b.min[other], b.max[other]]) {
                Some((d, mark)) => {
                    offset[axis] = d;
                    marks.push(mark);
                }
                None => offset[axis] = self.round(axis, b.min[axis]) - b.min[axis],
            }
        }
        offset
    }

    /// Snaps one value on `axis` (a dragged edge, a guide), else rounds it.
    pub fn snap_value(
        &self,
        axis: usize,
        v: f32,
        span: [f32; 2],
        marks: &mut Vec<SnapMark>,
    ) -> f32 {
        match self.snap_axis(axis, &[v], span) {
            Some((d, mark)) => {
                marks.push(mark);
                v + d
            }
            None => self.round(axis, v),
        }
    }

    /// Snaps a point: to the nearest point within reach, else per axis to
    /// lines, else to whole units.
    pub fn snap_point(&self, p: [f32; 2], marks: &mut Vec<SnapMark>) -> [f32; 2] {
        if let Some(&q) = self.points.nearest_neighbor(p) {
            if (q[0] - p[0]).hypot(q[1] - p[1]) <= self.threshold {
                marks.push(SnapMark::Point(q));
                return q;
            }
        }
        [
            self.snap_value(0, p[0], [p[1], p[1]], marks),
            self.snap_value(1, p[1], [p[0], p[0]], marks),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapper(settings: SnapSettings) -> Snapper {
        Snapper::new(
            vec![
                Rect::new(100.0, 100.0, 200.0, 150.0),
                Rect::new(5000.0, 0.0, 5010.0, 10.0),
            ],
            vec![GuideLine {
                axis: 0,
                value: 52.0,
                span: [0.0, 300.0],
            }],
            vec![[300.0, 300.0]],
            settings,
            2.0,
            Rect::new(0.0, 0.0, 400.0, 400.0),
            [0.5, 0.0],
        )
    }

    #[test]
    fn boxes_snap_edges_centers_and_guides() {
        let s = snapper(SnapSettings::default());
        let mut marks = Vec::new();
        // Left edge 1.5 from the guide (threshold 3 at zoom 2), top edge 2
        // from the box's bottom edge.
        let d = s.snap_box(&Rect::new(50.5, 152.0, 60.5, 160.0), &mut marks);
        assert_eq!(d, [1.5, -2.0]);
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0], SnapMark::Line([52.0, 0.0], [52.0, 300.0]));
        // Too far: whole units from the origin (x: .5).
        marks.clear();
        let d = s.snap_box(&Rect::new(20.2, 20.7, 30.0, 30.0), &mut marks);
        assert!(
            (d[0] - 0.3).abs() < 1e-5 && (d[1] - 0.3).abs() < 1e-5,
            "{d:?}"
        );
        assert!(marks.is_empty());
        // The box center snaps to the target's center (150).
        let d = s.snap_box(&Rect::new(139.0, 0.0, 159.0, 10.0), &mut marks);
        assert_eq!(d[0], 1.0);
    }

    #[test]
    fn off_screen_objects_do_not_snap() {
        let s = snapper(SnapSettings::default());
        let mut marks = Vec::new();
        // Not to the box edge at 5000, only to whole units (from x = 0.5).
        assert_eq!(s.snap_value(0, 5001.0, [0.0, 1.0], &mut marks), 5001.5);
        assert!(marks.is_empty());
    }

    #[test]
    fn points_beat_lines() {
        let s = snapper(SnapSettings::default());
        let mut marks = Vec::new();
        assert_eq!(s.snap_point([301.0, 299.0], &mut marks), [300.0, 300.0]);
        assert_eq!(marks, [SnapMark::Point([300.0, 300.0])]);
        // Corners of boxes are points too.
        marks.clear();
        assert_eq!(s.snap_point([199.0, 151.0], &mut marks), [200.0, 150.0]);
    }

    #[test]
    fn settings_turn_parts_off() {
        let s = snapper(SnapSettings {
            pixels: false,
            objects: false,
        });
        let mut marks = Vec::new();
        assert_eq!(s.snap_point([199.3, 151.2], &mut marks), [199.3, 151.2]);
        let s = snapper(SnapSettings {
            pixels: true,
            objects: false,
        });
        assert_eq!(s.snap_point([199.3, 151.2], &mut marks), [199.5, 151.0]);
        assert!(marks.is_empty());
    }
}
