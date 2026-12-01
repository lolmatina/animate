use animate_core::{FillRule, Shape, Vertex};

use crate::Rect;

/// Cubic Bézier handle length for approximating a quarter circle.
const KAPPA: f32 = 0.552_284_8;

/// A path command. Points are consumed from [`PathData::points`] in order:
/// `Move` and `Line` take one, `Cubic` takes three (two controls, then the end
/// point), `Close` takes none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Move,
    Line,
    Cubic,
    Close,
}

/// A backend-neutral path in local coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathData {
    pub verbs: Vec<Verb>,
    pub points: Vec<[f32; 2]>,
    pub fill_rule: FillRule,
}

impl PathData {
    pub fn move_to(&mut self, p: [f32; 2]) {
        self.verbs.push(Verb::Move);
        self.points.push(p);
    }

    pub fn line_to(&mut self, p: [f32; 2]) {
        self.verbs.push(Verb::Line);
        self.points.push(p);
    }

    pub fn cubic_to(&mut self, c1: [f32; 2], c2: [f32; 2], p: [f32; 2]) {
        self.verbs.push(Verb::Cubic);
        self.points.extend([c1, c2, p]);
    }

    pub fn close(&mut self) {
        self.verbs.push(Verb::Close);
    }

    pub fn is_empty(&self) -> bool {
        self.verbs.is_empty()
    }

    /// Bounds of all points, control points included. Always contains the
    /// curve (a Bézier lies inside its control polygon), but can be larger.
    pub fn bounds(&self) -> Option<Rect> {
        Rect::from_points(self.points.iter().copied())
    }

    /// An axis-aligned rectangle path, clockwise on screen.
    pub fn rect(rect: Rect) -> Self {
        let mut path = Self::default();
        let [x0, y0] = rect.min;
        let [x1, y1] = rect.max;
        path.move_to([x0, y0]);
        path.line_to([x1, y0]);
        path.line_to([x1, y1]);
        path.line_to([x0, y1]);
        path.close();
        path
    }
}

/// Builds the path of a shape in local coordinates. Groups have none.
pub fn build_path(shape: &Shape) -> Option<PathData> {
    match shape {
        Shape::Group => None,
        &Shape::Rect { w, h, r } => Some(rect_path(w, h, r)),
        &Shape::Ellipse { w, h } => Some(ellipse_path(w / 2.0, h / 2.0)),
        Shape::Path {
            contours,
            fill_rule,
        } => {
            let mut path = PathData {
                fill_rule: *fill_rule,
                ..PathData::default()
            };
            for contour in contours {
                add_contour(&mut path, &contour.vertices, contour.closed);
            }
            Some(path)
        }
    }
}

/// A `w` x `h` rectangle centered on the origin, with corner radius `r`
/// clamped to half the shorter side.
fn rect_path(w: f32, h: f32, r: f32) -> PathData {
    let (x0, y0, x1, y1) = (-w / 2.0, -h / 2.0, w / 2.0, h / 2.0);
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return PathData::rect(Rect::new(x0, y0, x1, y1));
    }
    let k = r * KAPPA;
    let mut path = PathData::default();
    path.move_to([x0 + r, y0]);
    path.line_to([x1 - r, y0]);
    path.cubic_to([x1 - r + k, y0], [x1, y0 + r - k], [x1, y0 + r]);
    path.line_to([x1, y1 - r]);
    path.cubic_to([x1, y1 - r + k], [x1 - r + k, y1], [x1 - r, y1]);
    path.line_to([x0 + r, y1]);
    path.cubic_to([x0 + r - k, y1], [x0, y1 - r + k], [x0, y1 - r]);
    path.line_to([x0, y0 + r]);
    path.cubic_to([x0, y0 + r - k], [x0 + r - k, y0], [x0 + r, y0]);
    path.close();
    path
}

/// An ellipse with radii `rx`, `ry` centered on the origin, as four cubics.
fn ellipse_path(rx: f32, ry: f32) -> PathData {
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    let mut path = PathData::default();
    path.move_to([rx, 0.0]);
    path.cubic_to([rx, ky], [kx, ry], [0.0, ry]);
    path.cubic_to([-kx, ry], [-rx, ky], [-rx, 0.0]);
    path.cubic_to([-rx, -ky], [-kx, -ry], [0.0, -ry]);
    path.cubic_to([kx, -ry], [rx, -ky], [rx, 0.0]);
    path.close();
    path
}

/// Appends one pen-tool contour. A segment is a cubic when either end has a
/// handle on that side, otherwise a line. Handles are relative to their
/// vertex. A contour without vertices adds nothing.
fn add_contour(path: &mut PathData, vertices: &[Vertex], closed: bool) {
    let Some(first) = vertices.first() else {
        return;
    };
    path.move_to([first.x, first.y]);
    for pair in vertices.windows(2) {
        segment(path, &pair[0], &pair[1]);
    }
    if closed {
        if let [.., last] = vertices {
            if vertices.len() > 1 {
                segment(path, last, first);
            }
        }
        path.close();
    }
}

fn segment(path: &mut PathData, from: &Vertex, to: &Vertex) {
    let end = [to.x, to.y];
    match (from.out_handle, to.in_handle) {
        (None, None) => path.line_to(end),
        (out, inn) => {
            let c1 = out.map_or([from.x, from.y], |[dx, dy]| [from.x + dx, from.y + dy]);
            let c2 = inn.map_or(end, |[dx, dy]| [to.x + dx, to.y + dy]);
            path.cubic_to(c1, c2, end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use animate_core::Contour;

    fn vertex(x: f32, y: f32, in_handle: Option<[f32; 2]>, out_handle: Option<[f32; 2]>) -> Vertex {
        Vertex {
            x,
            y,
            in_handle,
            out_handle,
        }
    }

    #[test]
    fn sharp_rect_is_four_lines() {
        let path = build_path(&Shape::Rect {
            w: 4.0,
            h: 2.0,
            r: 0.0,
        })
        .unwrap();
        use Verb::*;
        assert_eq!(path.verbs, [Move, Line, Line, Line, Close]);
        assert_eq!(path.bounds(), Some(Rect::new(-2.0, -1.0, 2.0, 1.0)));
    }

    #[test]
    fn rounded_rect_clamps_radius() {
        let path = build_path(&Shape::Rect {
            w: 4.0,
            h: 2.0,
            r: 5.0,
        })
        .unwrap();
        // Radius clamps to 1: the top edge starts at x = -1.
        assert_eq!(path.points[0], [-1.0, -1.0]);
        assert_eq!(path.bounds(), Some(Rect::new(-2.0, -1.0, 2.0, 1.0)));
    }

    #[test]
    fn ellipse_passes_through_axes() {
        let path = build_path(&Shape::Ellipse { w: 10.0, h: 6.0 }).unwrap();
        let ends: Vec<_> = path.points.iter().skip(3).step_by(3).copied().collect();
        assert_eq!(ends, [[0.0, 3.0], [-5.0, 0.0], [0.0, -3.0], [5.0, 0.0]]);
    }

    fn path(contours: Vec<(Vec<Vertex>, bool)>, fill_rule: FillRule) -> Shape {
        Shape::Path {
            contours: contours
                .into_iter()
                .map(|(vertices, closed)| Contour { vertices, closed })
                .collect(),
            fill_rule,
        }
    }

    #[test]
    fn vertex_handles_make_cubics() {
        let path = build_path(&path(
            vec![(
                vec![
                    vertex(0.0, 0.0, None, Some([1.0, 0.0])),
                    vertex(10.0, 0.0, None, None),
                    vertex(10.0, 10.0, Some([0.0, -2.0]), None),
                ],
                true,
            )],
            FillRule::Evenodd,
        ))
        .unwrap();
        use Verb::*;
        // v0 -> v1: out handle on v0. v1 -> v2: in handle on v2. Closing
        // v2 -> v0: no handles on that side, so a line.
        assert_eq!(path.verbs, [Move, Cubic, Cubic, Line, Close]);
        assert_eq!(&path.points[1..4], [[1.0, 0.0], [10.0, 0.0], [10.0, 0.0]]);
        assert_eq!(&path.points[4..7], [[10.0, 0.0], [10.0, 8.0], [10.0, 10.0]]);
        assert_eq!(path.fill_rule, FillRule::Evenodd);
    }

    #[test]
    fn closing_segment_uses_handles() {
        let path = build_path(&path(
            vec![(
                vec![
                    vertex(0.0, 0.0, Some([-1.0, 0.0]), None),
                    vertex(10.0, 0.0, None, None),
                ],
                true,
            )],
            FillRule::Nonzero,
        ))
        .unwrap();
        use Verb::*;
        assert_eq!(path.verbs, [Move, Line, Cubic, Close]);
        assert_eq!(&path.points[2..5], [[10.0, 0.0], [-1.0, 0.0], [0.0, 0.0]]);
    }

    #[test]
    fn each_contour_is_a_subpath() {
        let line = |x| {
            vec![
                vertex(x, 0.0, None, None),
                vertex(x + 1.0, 0.0, None, None),
                vertex(x, 1.0, None, None),
            ]
        };
        let path = build_path(&path(
            vec![(line(0.0), true), (vec![], true), (line(5.0), false)],
            FillRule::Evenodd,
        ))
        .unwrap();
        use Verb::*;
        // The empty contour adds nothing; the open one has no Close.
        assert_eq!(
            path.verbs,
            [Move, Line, Line, Line, Close, Move, Line, Line]
        );
        assert_eq!(path.points[4], [5.0, 0.0]);
        assert_eq!(path.fill_rule, FillRule::Evenodd);
    }

    #[test]
    fn groups_and_empty_paths() {
        assert_eq!(build_path(&Shape::Group), None);
        for contours in [vec![], vec![(vec![], true)]] {
            let empty = build_path(&path(contours, FillRule::Nonzero)).unwrap();
            assert!(empty.is_empty());
            assert_eq!(empty.bounds(), None);
        }
    }
}
