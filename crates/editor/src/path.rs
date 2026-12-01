//! Path editing on contours: conversion from path data, segment splits,
//! vertex removal, handle modes (`docs/design/phase-2-editor.md`, milestone 5
//! plan). Pure functions on the document's geometry; tools and commands call
//! them and write the result with `Tx::set_node`.

use animate_geometry::{PathData, Verb};

use crate::model::*;

/// Handles shorter than this are treated as missing.
const TINY: f32 = 1e-4;

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn scale(a: [f32; 2], s: f32) -> [f32; 2] {
    [a[0] * s, a[1] * s]
}

fn len(a: [f32; 2]) -> f32 {
    a[0].hypot(a[1])
}

fn lerp(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn normalized(a: [f32; 2]) -> Option<[f32; 2]> {
    let l = len(a);
    (l > TINY).then(|| scale(a, 1.0 / l))
}

/// `None` for a zero-length handle.
fn handle(h: [f32; 2]) -> Option<[f32; 2]> {
    (len(h) > TINY).then_some(h)
}

impl Vertex {
    pub fn pos(&self) -> [f32; 2] {
        [self.x, self.y]
    }

    /// The handle on `side` as an absolute point, if any.
    pub fn handle_point(&self, side: Side) -> Option<[f32; 2]> {
        self.handle(side).map(|h| add(self.pos(), h))
    }

    pub fn handle(&self, side: Side) -> Option<[f32; 2]> {
        match side {
            Side::In => self.in_handle,
            Side::Out => self.out_handle,
        }
    }

    fn handle_mut(&mut self, side: Side) -> &mut Option<[f32; 2]> {
        match side {
            Side::In => &mut self.in_handle,
            Side::Out => &mut self.out_handle,
        }
    }
}

/// Which handle of a vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    In,
    Out,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::In => Self::Out,
            Self::Out => Self::In,
        }
    }
}

/// The mode that describes a vertex's handles as they are.
pub fn infer_mode(v: &Vertex) -> HandleMode {
    match (v.in_handle, v.out_handle) {
        (None, None) => HandleMode::Corner,
        (Some(i), Some(o)) => {
            let (li, lo) = (len(i), len(o));
            let cross = i[0] * o[1] - i[1] * o[0];
            let dot = i[0] * o[0] + i[1] * o[1];
            if cross.abs() <= 1e-3 * li * lo && dot < 0.0 {
                if (li - lo).abs() <= 1e-3 * li.max(lo) {
                    HandleMode::Mirrored
                } else {
                    HandleMode::Asymmetric
                }
            } else {
                HandleMode::Detached
            }
        }
        _ => HandleMode::Detached,
    }
}

/// The contours of a path (from `build_path`), with each vertex's mode
/// inferred from its handles. A closed contour that ends on its start point
/// drops the duplicate vertex.
pub fn contours_from_path(path: &PathData) -> Vec<Contour> {
    let mut out: Vec<Contour> = Vec::new();
    let mut points = path.points.iter().copied();
    for verb in &path.verbs {
        match verb {
            Verb::Move => {
                let Some(p) = points.next() else { break };
                out.push(Contour {
                    closed: false,
                    vertices: vec![Vertex::at(p[0], p[1])],
                });
            }
            Verb::Line => {
                let Some(p) = points.next() else { break };
                if let Some(c) = out.last_mut() {
                    c.vertices.push(Vertex::at(p[0], p[1]));
                }
            }
            Verb::Cubic => {
                let (Some(c1), Some(c2), Some(p)) = (points.next(), points.next(), points.next())
                else {
                    break;
                };
                if let Some(c) = out.last_mut() {
                    if let Some(prev) = c.vertices.last_mut() {
                        prev.out_handle = handle(sub(c1, prev.pos()));
                    }
                    let mut v = Vertex::at(p[0], p[1]);
                    v.in_handle = handle(sub(c2, p));
                    c.vertices.push(v);
                }
            }
            Verb::Close => {
                if let Some(c) = out.last_mut() {
                    c.closed = true;
                    if c.vertices.len() > 1 {
                        let (first, last) = (c.vertices[0], c.vertices[c.vertices.len() - 1]);
                        if len(sub(first.pos(), last.pos())) <= TINY {
                            c.vertices[0].in_handle = last.in_handle;
                            c.vertices.pop();
                        }
                    }
                }
            }
        }
    }
    for v in out.iter_mut().flat_map(|c| c.vertices.iter_mut()) {
        v.mode = infer_mode(v);
    }
    out
}

/// Number of segments of a contour.
pub fn segment_count(c: &Contour) -> usize {
    match c.vertices.len() {
        0 => 0,
        n if c.closed && n > 1 => n,
        n => n - 1,
    }
}

/// The cubic control points of segment `seg` (from vertex `seg` to the
/// next). Lines have their controls on their ends.
pub fn segment_points(c: &Contour, seg: usize) -> [[f32; 2]; 4] {
    let a = c.vertices[seg];
    let b = c.vertices[(seg + 1) % c.vertices.len()];
    [
        a.pos(),
        a.handle_point(Side::Out).unwrap_or(a.pos()),
        b.handle_point(Side::In).unwrap_or(b.pos()),
        b.pos(),
    ]
}

fn cubic_at(p: &[[f32; 2]; 4], t: f32) -> [f32; 2] {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0],
        a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1],
    ]
}

/// The point of the path nearest to `p`: (contour, segment, t, distance).
pub fn nearest_segment(contours: &[Contour], p: [f32; 2]) -> Option<(usize, usize, f32, f32)> {
    const STEPS: usize = 48;
    let mut best: Option<(usize, usize, f32, f32)> = None;
    for (ci, c) in contours.iter().enumerate() {
        for seg in 0..segment_count(c) {
            let pts = segment_points(c, seg);
            let d = |t: f32| len(sub(cubic_at(&pts, t), p));
            let mut t_best = 0.0;
            let mut d_best = f32::INFINITY;
            for i in 0..=STEPS {
                let t = i as f32 / STEPS as f32;
                let dt = d(t);
                if dt < d_best {
                    (t_best, d_best) = (t, dt);
                }
            }
            // Refine around the best sample.
            let mut step = 1.0 / STEPS as f32;
            for _ in 0..8 {
                step /= 2.0;
                for t in [t_best - step, t_best + step] {
                    let t = t.clamp(0.0, 1.0);
                    let dt = d(t);
                    if dt < d_best {
                        (t_best, d_best) = (t, dt);
                    }
                }
            }
            if best.is_none_or(|b| d_best < b.3) {
                best = Some((ci, seg, t_best, d_best));
            }
        }
    }
    best
}

/// Inserts a vertex on segment `seg` at `t` without changing the shape (de
/// Casteljau). Returns the new vertex's index.
pub fn split_segment(c: &mut Contour, seg: usize, t: f32) -> usize {
    let n = c.vertices.len();
    let next = (seg + 1) % n;
    let [p0, p1, p2, p3] = segment_points(c, seg);
    let curved = c.vertices[seg].out_handle.is_some() || c.vertices[next].in_handle.is_some();
    let mut v = if curved {
        let (q0, q1, q2) = (lerp(p0, p1, t), lerp(p1, p2, t), lerp(p2, p3, t));
        let (r0, r1) = (lerp(q0, q1, t), lerp(q1, q2, t));
        let s = lerp(r0, r1, t);
        c.vertices[seg].out_handle = handle(sub(q0, p0));
        c.vertices[next].in_handle = handle(sub(q2, p3));
        let mut v = Vertex::at(s[0], s[1]);
        v.in_handle = handle(sub(r0, s));
        v.out_handle = handle(sub(r1, s));
        v
    } else {
        let s = lerp(p0, p3, t);
        Vertex::at(s[0], s[1])
    };
    v.mode = infer_mode(&v);
    c.vertices.insert(seg + 1, v);
    seg + 1
}

/// Removes vertices (any order); contours left empty are removed.
pub fn remove_vertices(contours: &mut Vec<Contour>, refs: &[VertexRef]) {
    let mut refs = refs.to_vec();
    refs.sort();
    refs.dedup();
    for r in refs.iter().rev() {
        if let Some(c) = contours.get_mut(r.contour) {
            if r.index < c.vertices.len() {
                c.vertices.remove(r.index);
            }
        }
    }
    contours.retain(|c| !c.vertices.is_empty());
}

/// Reverses a contour's direction (handles swap sides).
pub fn reverse(c: &mut Contour) {
    c.vertices.reverse();
    for v in &mut c.vertices {
        std::mem::swap(&mut v.in_handle, &mut v.out_handle);
    }
    if c.closed && c.vertices.len() > 1 {
        // Keep the same start vertex.
        c.vertices.rotate_right(1);
    }
}

/// Sets one handle (relative to its vertex) and keeps the other in line with
/// the vertex's mode.
pub fn set_handle(v: &mut Vertex, side: Side, h: Option<[f32; 2]>) {
    *v.handle_mut(side) = h.and_then(handle);
    let Some(h) = v.handle(side) else { return };
    let other = v.handle(side.other());
    let follow = match v.mode {
        HandleMode::Mirrored => Some(scale(h, -1.0)),
        HandleMode::Asymmetric => {
            let length = other.map_or(len(h), len);
            normalized(h).map(|n| scale(n, -length))
        }
        HandleMode::Corner | HandleMode::Detached => None,
    };
    if let Some(f) = follow {
        *v.handle_mut(side.other()) = Some(f);
    }
}

/// Changes a vertex's mode, adjusting its handles: `corner` removes them,
/// `mirrored` and `asymmetric` make them collinear (creating them along the
/// neighbors' direction when missing), `detached` keeps them.
pub fn set_mode(c: &mut Contour, index: usize, mode: HandleMode) {
    let n = c.vertices.len();
    let neighbor = |offset: isize| -> Option<[f32; 2]> {
        let i = index as isize + offset;
        if (0..n as isize).contains(&i) {
            Some(c.vertices[i as usize].pos())
        } else if c.closed && n > 1 {
            Some(c.vertices[i.rem_euclid(n as isize) as usize].pos())
        } else {
            None
        }
    };
    let (prev, next) = (neighbor(-1), neighbor(1));
    let v = &mut c.vertices[index];
    v.mode = mode;
    let p = v.pos();
    match mode {
        HandleMode::Corner => {
            v.in_handle = None;
            v.out_handle = None;
        }
        HandleMode::Detached => {}
        HandleMode::Mirrored | HandleMode::Asymmetric => {
            // Direction from the in side to the out side.
            let dir = match (v.in_handle, v.out_handle) {
                (Some(i), Some(o)) => normalized(sub(o, i)),
                (Some(i), None) => normalized(scale(i, -1.0)),
                (None, Some(o)) => normalized(o),
                (None, None) => match (prev, next) {
                    (Some(a), Some(b)) => normalized(sub(b, a)),
                    (None, Some(b)) => normalized(sub(b, p)),
                    (Some(a), None) => normalized(sub(p, a)),
                    (None, None) => None,
                },
            };
            let Some(dir) = dir else { return };
            let fallback = |q: Option<[f32; 2]>| q.map_or(0.0, |q| len(sub(q, p)) / 3.0);
            let li = v.in_handle.map_or_else(|| fallback(prev), len);
            let lo = v.out_handle.map_or_else(|| fallback(next), len);
            let (li, lo) = if mode == HandleMode::Mirrored {
                let avg = if li > TINY && lo > TINY {
                    (li + lo) / 2.0
                } else {
                    li.max(lo)
                };
                (avg, avg)
            } else {
                (li.max(TINY * 10.0), lo.max(TINY * 10.0))
            };
            v.in_handle = handle(scale(dir, -li));
            v.out_handle = handle(scale(dir, lo));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use animate_core::Shape;
    use animate_geometry::build_path;

    fn square() -> Contour {
        Contour {
            closed: true,
            vertices: vec![
                Vertex::at(0.0, 0.0),
                Vertex::at(10.0, 0.0),
                Vertex::at(10.0, 10.0),
                Vertex::at(0.0, 10.0),
            ],
        }
    }

    #[test]
    fn ellipse_converts_to_four_mirrored_vertices() {
        let path = build_path(&Shape::Ellipse { w: 20.0, h: 10.0 }).unwrap();
        let contours = contours_from_path(&path);
        assert_eq!(contours.len(), 1);
        assert!(contours[0].closed);
        assert_eq!(contours[0].vertices.len(), 4);
        assert!(
            contours[0]
                .vertices
                .iter()
                .all(|v| v.mode == HandleMode::Mirrored)
        );
    }

    #[test]
    fn rect_converts_to_four_corners() {
        let path = build_path(&Shape::Rect {
            w: 20.0,
            h: 10.0,
            r: 0.0,
        })
        .unwrap();
        let contours = contours_from_path(&path);
        assert_eq!(contours[0].vertices.len(), 4);
        assert!(
            contours[0]
                .vertices
                .iter()
                .all(|v| v.mode == HandleMode::Corner)
        );
    }

    #[test]
    fn splitting_keeps_the_curve() {
        let path = build_path(&Shape::Ellipse { w: 20.0, h: 20.0 }).unwrap();
        let mut c = contours_from_path(&path).remove(0);
        let before = segment_points(&c, 0);
        let mid = cubic_at(&before, 0.3);
        let i = split_segment(&mut c, 0, 0.3);
        assert!(len(sub(c.vertices[i].pos(), mid)) < 1e-4);
        assert_eq!(c.vertices[i].mode, HandleMode::Asymmetric);
        // A point of the second half lies on the original curve.
        let half = segment_points(&c, i);
        let q = cubic_at(&half, 0.5);
        let original = cubic_at(&before, 0.65);
        assert!(len(sub(q, original)) < 1e-3, "{q:?} {original:?}");
        // Lines split into corners.
        let mut s = square();
        split_segment(&mut s, 3, 0.5);
        assert_eq!(s.vertices[4].pos(), [0.0, 5.0]);
        assert_eq!(s.vertices[4].mode, HandleMode::Corner);
    }

    #[test]
    fn nearest_finds_the_segment() {
        let (c, seg, t, d) = nearest_segment(&[square()], [5.0, 11.0]).unwrap();
        assert_eq!((c, seg), (0, 2));
        assert!((t - 0.5).abs() < 1e-3 && (d - 1.0).abs() < 1e-3);
    }

    #[test]
    fn modes_shape_handles() {
        let mut c = square();
        set_mode(&mut c, 1, HandleMode::Mirrored);
        let v = c.vertices[1];
        assert_eq!(v.mode, HandleMode::Mirrored);
        let (i, o) = (v.in_handle.unwrap(), v.out_handle.unwrap());
        assert!(len(add(i, o)) < 1e-4, "opposite and equal");
        let mut v = c.vertices[1];
        set_handle(&mut v, Side::Out, Some([0.0, 8.0]));
        assert_eq!(v.in_handle, Some([0.0, -8.0]));
        v.mode = HandleMode::Asymmetric;
        set_handle(&mut v, Side::Out, Some([4.0, 0.0]));
        assert!(len(sub(v.in_handle.unwrap(), [-8.0, 0.0])) < 1e-4);
        v.mode = HandleMode::Detached;
        set_handle(&mut v, Side::Out, Some([0.0, 1.0]));
        assert!(len(sub(v.in_handle.unwrap(), [-8.0, 0.0])) < 1e-4);
        set_mode(&mut c, 1, HandleMode::Corner);
        assert_eq!(c.vertices[1].in_handle, None);
    }

    #[test]
    fn removing_and_reversing() {
        let mut contours = vec![square(), square()];
        remove_vertices(
            &mut contours,
            &[
                VertexRef::new(1, 0),
                VertexRef::new(1, 1),
                VertexRef::new(1, 2),
                VertexRef::new(1, 3),
                VertexRef::new(0, 2),
            ],
        );
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].vertices.len(), 3);
        let mut c = square();
        c.closed = false;
        c.vertices[0].out_handle = Some([1.0, 0.0]);
        reverse(&mut c);
        assert_eq!(c.vertices[3].pos(), [0.0, 0.0]);
        assert_eq!(c.vertices[3].in_handle, Some([1.0, 0.0]));
    }
}
