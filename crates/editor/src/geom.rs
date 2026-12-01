//! Geometry for tools: flattening, hit tests and bounds.

use animate_core::{FillRule, Mat2D, Shape};
use animate_geometry::{PathData, Rect, Verb};

/// A flattened contour.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline {
    pub points: Vec<[f32; 2]>,
    pub closed: bool,
}

/// Flattens a path into polylines; curves deviate at most about `tolerance`.
pub fn flatten(path: &PathData, tolerance: f32) -> Vec<Polyline> {
    let mut out: Vec<Polyline> = Vec::new();
    let mut points = path.points.iter().copied();
    let mut current = [0.0, 0.0];
    for verb in &path.verbs {
        match verb {
            Verb::Move => {
                let Some(p) = points.next() else { break };
                out.push(Polyline {
                    points: vec![p],
                    closed: false,
                });
                current = p;
            }
            Verb::Line => {
                let Some(p) = points.next() else { break };
                open(&mut out, current).points.push(p);
                current = p;
            }
            Verb::Cubic => {
                let (Some(c1), Some(c2), Some(p)) = (points.next(), points.next(), points.next())
                else {
                    break;
                };
                let line = open(&mut out, current);
                let length = dist(current, c1) + dist(c1, c2) + dist(c2, p);
                let n = (length / tolerance.max(1e-6))
                    .sqrt()
                    .ceil()
                    .clamp(1.0, 64.0) as usize;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    line.points.push(cubic(current, c1, c2, p, t));
                }
                current = p;
            }
            Verb::Close => {
                if let Some(last) = out.last_mut() {
                    last.closed = true;
                    current = last.points[0];
                }
            }
        }
    }
    out
}

fn open(out: &mut Vec<Polyline>, at: [f32; 2]) -> &mut Polyline {
    if out.last().is_none_or(|l| l.closed) {
        out.push(Polyline {
            points: vec![at],
            closed: false,
        });
    }
    out.last_mut().expect("just ensured")
}

fn cubic(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2], t: f32) -> [f32; 2] {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
        a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
    ]
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Whether `p` is inside the filled area. Open contours fill as if closed,
/// like the renderers.
pub fn fill_contains(lines: &[Polyline], rule: FillRule, p: [f32; 2]) -> bool {
    let mut winding = 0i32;
    for line in lines {
        let pts = &line.points;
        if pts.len() < 2 {
            continue;
        }
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if a[1] <= p[1] {
                if b[1] > p[1] && cross(a, b, p) > 0.0 {
                    winding += 1;
                }
            } else if b[1] <= p[1] && cross(a, b, p) < 0.0 {
                winding -= 1;
            }
        }
    }
    match rule {
        FillRule::Nonzero => winding != 0,
        FillRule::Evenodd => winding % 2 != 0,
    }
}

fn cross(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1])
}

/// Distance from `p` to the outline (closed contours include their closing
/// segment).
pub fn outline_distance(lines: &[Polyline], p: [f32; 2]) -> f32 {
    let mut best = f32::INFINITY;
    for line in lines {
        let pts = &line.points;
        let segments = if line.closed {
            pts.len()
        } else {
            pts.len() - 1
        };
        if pts.len() == 1 {
            best = best.min(dist(pts[0], p));
        }
        for i in 0..segments {
            best = best.min(segment_distance(pts[i], pts[(i + 1) % pts.len()], p));
        }
    }
    best
}

fn segment_distance(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist([a[0] + t * dx, a[1] + t * dy], p)
}

/// Control-point bounds of a shape's geometry (contains the shape), without
/// building its path. `None` for groups and empty paths.
pub fn shape_bounds(shape: &Shape) -> Option<Rect> {
    match shape {
        Shape::Group => None,
        &Shape::Rect { w, h, .. } | &Shape::Ellipse { w, h } => {
            Some(Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0))
        }
        Shape::Path { contours, .. } => Rect::from_points(contours.iter().flat_map(|c| {
            c.vertices.iter().flat_map(|v| {
                [Some([0.0, 0.0]), v.in_handle, v.out_handle]
                    .into_iter()
                    .flatten()
                    .map(move |[dx, dy]| [v.x + dx, v.y + dy])
            })
        })),
    }
}

/// Control-point bounds of a document geometry (see [`shape_bounds`]).
pub fn geometry_bounds(g: &crate::model::Geometry) -> Option<Rect> {
    use crate::model::Geometry;
    match g {
        Geometry::Group => None,
        &Geometry::Rect { w, h, .. } | &Geometry::Ellipse { w, h } => {
            Some(Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0))
        }
        Geometry::Path { contours, .. } => Rect::from_points(contours.iter().flat_map(|c| {
            c.vertices.iter().flat_map(|v| {
                [Some([0.0, 0.0]), v.in_handle, v.out_handle]
                    .into_iter()
                    .flatten()
                    .map(move |[dx, dy]| [v.x + dx, v.y + dy])
            })
        })),
    }
}

/// True when `m` only translates.
pub fn is_translation(m: &Mat2D) -> bool {
    const E: f32 = 1e-5;
    (m.a - 1.0).abs() < E && m.b.abs() < E && m.c.abs() < E && (m.d - 1.0).abs() < E
}

/// Splits `m` into a node transform with the given origin: `T(x, y) ·
/// R(rotation) · S(sx, sy) · T(-origin)`. `None` when `m` skews (or is
/// singular), which a node transform cannot express.
pub fn decompose(m: &Mat2D, origin: [f32; 2]) -> Option<crate::model::Transform> {
    let sx = m.a.hypot(m.b);
    if sx < 1e-9 {
        return None;
    }
    let (cos, sin) = (m.a / sx, m.b / sx);
    // The second column must be R · (0, sy).
    let sy = cos * m.d - sin * m.c;
    let skew = cos * m.c + sin * m.d;
    if skew.abs() > 1e-4 * sx.max(sy.abs()) || sy.abs() < 1e-9 {
        return None;
    }
    let (x, y) = m.transform_point(origin[0], origin[1]);
    Some(crate::model::Transform {
        x,
        y,
        rotation: sin.atan2(cos).to_degrees(),
        scale_x: sx,
        scale_y: sy,
        origin_x: origin[0],
        origin_y: origin[1],
    })
}

/// The four corners of `rect` mapped by `m`, in order (top-left, top-right,
/// bottom-right, bottom-left before mapping).
pub fn corners(rect: &Rect, m: &Mat2D) -> [[f32; 2]; 4] {
    [
        [rect.min[0], rect.min[1]],
        [rect.max[0], rect.min[1]],
        [rect.max[0], rect.max[1]],
        [rect.min[0], rect.max[1]],
    ]
    .map(|[x, y]| {
        let (x, y) = m.transform_point(x, y);
        [x, y]
    })
}

/// Bounding box of `rect` mapped by `m`.
pub fn mapped_bounds(rect: &Rect, m: &Mat2D) -> Rect {
    Rect::from_points(corners(rect, m)).expect("four points")
}

/// Maps every point of a path (for drawing it in another space).
pub fn map_path(path: &PathData, m: &Mat2D) -> PathData {
    PathData {
        verbs: path.verbs.clone(),
        points: path
            .points
            .iter()
            .map(|&[x, y]| {
                let (x, y) = m.transform_point(x, y);
                [x, y]
            })
            .collect(),
        fill_rule: path.fill_rule,
    }
}

/// The scale a transform applies to lengths (geometric mean of its axes).
pub fn scale_of(m: &Mat2D) -> f32 {
    (m.a * m.d - m.b * m.c).abs().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use animate_geometry::build_path;

    fn ring() -> PathData {
        let mut path = PathData::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        let inner = PathData::rect(Rect::new(3.0, 3.0, 7.0, 7.0));
        path.verbs.extend(&inner.verbs);
        path.points.extend(&inner.points);
        path
    }

    #[test]
    fn fill_rules() {
        let lines = flatten(&ring(), 0.1);
        assert!(fill_contains(&lines, FillRule::Nonzero, [5.0, 5.0]));
        assert!(!fill_contains(&lines, FillRule::Evenodd, [5.0, 5.0]));
        assert!(fill_contains(&lines, FillRule::Evenodd, [1.0, 5.0]));
        assert!(!fill_contains(&lines, FillRule::Nonzero, [11.0, 5.0]));
    }

    #[test]
    fn curves_are_flattened_within_tolerance() {
        let ellipse = build_path(&Shape::Ellipse { w: 20.0, h: 20.0 }).unwrap();
        let lines = flatten(&ellipse, 0.05);
        assert!(lines[0].closed);
        for p in &lines[0].points {
            assert!((p[0].hypot(p[1]) - 10.0).abs() < 0.1, "{p:?}");
        }
        assert!(fill_contains(&lines, FillRule::Nonzero, [6.0, 6.0]));
        assert!(!fill_contains(&lines, FillRule::Nonzero, [8.0, 8.0]));
    }

    #[test]
    fn outline_distance_of_open_and_closed() {
        let mut open = PathData::default();
        open.move_to([0.0, 0.0]);
        open.line_to([10.0, 0.0]);
        let lines = flatten(&open, 0.1);
        assert_eq!(outline_distance(&lines, [5.0, 3.0]), 3.0);
        assert_eq!(outline_distance(&lines, [-4.0, 3.0]), 5.0);
        let closed = flatten(&PathData::rect(Rect::new(0.0, 0.0, 10.0, 10.0)), 0.1);
        assert_eq!(outline_distance(&closed, [-1.0, 5.0]), 1.0);
    }

    #[test]
    fn shape_bounds_include_handles() {
        let shape = Shape::Path {
            contours: vec![animate_core::Contour {
                closed: false,
                vertices: vec![
                    animate_core::Vertex {
                        x: 0.0,
                        y: 0.0,
                        in_handle: None,
                        out_handle: Some([0.0, -8.0]),
                    },
                    animate_core::Vertex {
                        x: 10.0,
                        y: 2.0,
                        in_handle: None,
                        out_handle: None,
                    },
                ],
            }],
            fill_rule: FillRule::Nonzero,
        };
        assert_eq!(shape_bounds(&shape), Some(Rect::new(0.0, -8.0, 10.0, 2.0)));
        assert_eq!(
            shape_bounds(&Shape::Rect {
                w: 4.0,
                h: 2.0,
                r: 0.0
            }),
            Some(Rect::new(-2.0, -1.0, 2.0, 1.0))
        );
    }
}
