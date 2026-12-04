//! `usvg` tree → editor nodes (`docs/design/phase-2-editor.md`, "Milestone 8
//! plan"). The result is a [`ClipNode`] tree without tracks, inserted the way
//! paste inserts nodes.
//!
//! Transforms: a group's matrix becomes its node transform when it has no
//! skew. Otherwise the group gets the identity and the matrix is "pending":
//! pushed into the children, down to paths, where it is baked into the
//! vertices and paints.

use std::collections::HashSet;

use animate_core::{MAX_CLIP_DEPTH, Mat2D, StrokeStyle};
use animate_format::{StrokeCap, StrokeJoin};
use animate_geometry::{PathData, Rect};
use usvg::tiny_skia_path::PathSegment;

use super::report::{Kind, Report};
use crate::{
    clipboard::ClipNode,
    geom::decompose,
    model::*,
    path::{contours_from_path, reverse, segment_count, segment_points},
};

/// Relative tolerance for "no skew" and "uniform scale" checks.
const EPS: f32 = 1e-4;

pub(crate) fn mat(t: usvg::Transform) -> Mat2D {
    Mat2D {
        a: t.sx,
        b: t.ky,
        c: t.kx,
        d: t.sy,
        e: t.tx,
        f: t.ty,
    }
}

fn apply(m: &Mat2D, p: [f32; 2]) -> [f32; 2] {
    let (x, y) = m.transform_point(p[0], p[1]);
    [x, y]
}

fn det(m: &Mat2D) -> f32 {
    m.a * m.d - m.b * m.c
}

/// Rotation, mirror and uniform scale only (circles stay circles).
fn is_similarity(m: &Mat2D) -> bool {
    let tol = EPS
        * m.a
            .abs()
            .max(m.b.abs())
            .max(m.c.abs())
            .max(m.d.abs())
            .max(1e-6);
    let rotation = (m.a - m.d).abs() <= tol && (m.b + m.c).abs() <= tol;
    let mirrored = (m.a + m.d).abs() <= tol && (m.b - m.c).abs() <= tol;
    rotation || mirrored
}

/// A group's ID for the report: its own, or for the group `usvg` makes
/// around one element (for its opacity, clip, mask, filter or blend mode),
/// that element's.
fn report_id(g: &usvg::Group) -> &str {
    match (g.id(), g.children()) {
        ("", [only]) => only.id(),
        (id, _) => id,
    }
}

fn name_of(id: &str) -> Option<String> {
    (!id.is_empty()).then(|| id.to_owned())
}

fn node(data: NodeData, children: Vec<ClipNode>) -> ClipNode {
    ClipNode {
        data,
        children,
        tracks: Vec::new(),
    }
}

/// A clip shape's geometry, or `None` for one that clips everything away.
type ClipShape = Option<(Vec<Contour>, FillRule)>;

/// Maps a `usvg` tree and collects the report.
#[derive(Default)]
pub(crate) struct Mapper {
    pub report: Report,
    /// Element IDs that occur in the source. `usvg` makes up IDs for clip
    /// paths it creates (`<symbol>` and nested `<svg>` viewports); those
    /// never name layers.
    pub source_ids: HashSet<String>,
}

impl Mapper {
    /// A clip or mask ID as a layer ID and name, when it is the source's.
    fn source_id(&self, id: &str) -> String {
        if self.source_ids.contains(id) {
            id.to_owned()
        } else {
            String::new()
        }
    }

    /// The import group: the SVG's content under one group named `name`.
    pub fn root(&mut self, tree: &usvg::Tree, name: &str) -> ClipNode {
        let mut root = match self.group(tree.root(), Mat2D::IDENTITY, 0) {
            Some(root) => root,
            None => node(NodeData::new("", Geometry::Group), Vec::new()),
        };
        fold(&mut root);
        // The `viewBox` mapping arrives as one plain group around everything.
        if let [only] = &root.children[..] {
            if plain_group(only) && root.data.opacity == 1.0 && !root.data.hidden {
                let only = root.children.pop().expect("one child");
                root.data.transform = only.data.transform;
                root.children = only.children;
            }
        }
        root.data.id = String::new();
        root.data.name = Some(name.to_owned());
        root
    }

    /// A group with its clips and children; `None` when nothing in it can be
    /// imported. `pending` maps the group's parent space into its node's
    /// parent space; `depth` counts the clips in effect.
    fn group(&mut self, g: &usvg::Group, pending: Mat2D, mut depth: u32) -> Option<ClipNode> {
        let local = pending * mat(g.transform());
        let (transform, inner) = match decompose(&local, [0.0, 0.0]) {
            Some(t) => (t, Mat2D::IDENTITY),
            None => (Transform::default(), local),
        };
        let mut data = NodeData::new(g.id(), Geometry::Group);
        data.name = name_of(g.id());
        data.transform = transform;
        data.opacity = g.opacity().get();
        if g.blend_mode() != usvg::BlendMode::Normal {
            self.report.add(Kind::Blend, report_id(g));
        }
        for _ in g.filters() {
            self.report.add(Kind::Filter, report_id(g));
        }

        let mut clips: Vec<(ClipShape, String)> = Vec::new();
        if let Some(clip) = g.clip_path() {
            clips.extend(self.clip_path(clip, inner));
        }
        if let Some(mask) = g.mask() {
            match self.mask(mask, inner) {
                Some(shapes) => clips.extend(shapes),
                None => self.report.add(Kind::Mask, report_id(g)),
            }
        }
        let mut children = Vec::new();
        for (shape, name) in clips {
            let Some((contours, fill_rule)) = shape else {
                // Clips everything away: keep the content, hidden.
                data.hidden = true;
                continue;
            };
            if depth >= MAX_CLIP_DEPTH {
                self.report.add(Kind::ClipDepth, &name);
                continue;
            }
            depth += 1;
            let mut clip = NodeData::new(
                name.clone(),
                Geometry::Path {
                    contours,
                    fill_rule,
                },
            );
            clip.name = name_of(&name);
            clip.clip = true;
            children.push(node(clip, Vec::new()));
        }
        let clip_count = children.len();

        for child in g.children() {
            match child {
                usvg::Node::Group(c) => children.extend(self.group(c, inner, depth)),
                usvg::Node::Path(p) => children.extend(self.path(p, inner)),
                // Counted by the XML scan (text is skipped by `usvg` anyway).
                usvg::Node::Image(_) | usvg::Node::Text(_) => {}
            }
        }
        if children.len() == clip_count {
            return None;
        }
        Some(node(data, children))
    }

    /// One shape, or two when its stroke is painted below its fill.
    fn path(&mut self, p: &usvg::Path, pending: Mat2D) -> Vec<ClipNode> {
        let fill = p.fill().and_then(|f| self.fill(f, &pending, p.id()));
        let stroke = p.stroke().and_then(|s| self.stroke(s, &pending, p.id()));
        if fill.is_none() && stroke.is_none() {
            return Vec::new();
        }
        let contours = contours(p.data(), &pending);
        if contours.is_empty() {
            return Vec::new();
        }
        let fill_rule = p.fill().map_or(FillRule::Nonzero, |f| rule(f.rule()));
        let mut data = NodeData::new(
            p.id(),
            Geometry::Path {
                contours,
                fill_rule,
            },
        );
        data.name = name_of(p.id());
        data.hidden = !p.is_visible();
        if p.paint_order() == usvg::PaintOrder::StrokeAndFill {
            if let (Some(fill), Some(stroke)) = (fill.clone(), stroke.clone()) {
                let mut below = data.clone();
                below.id = String::new();
                below.name = (!p.id().is_empty()).then(|| format!("{} stroke", p.id()));
                below.strokes = vec![stroke];
                data.fills = vec![fill];
                return vec![node(below, Vec::new()), node(data, Vec::new())];
            }
        }
        data.fills = fill.into_iter().collect();
        data.strokes = stroke.into_iter().collect();
        vec![node(data, Vec::new())]
    }

    fn fill(&mut self, f: &usvg::Fill, m: &Mat2D, id: &str) -> Option<Paint> {
        let kind = self.paint(f.paint(), f.opacity().get(), m, id)?;
        Some(Paint { kind, stroke: None })
    }

    fn stroke(&mut self, s: &usvg::Stroke, m: &Mat2D, id: &str) -> Option<Paint> {
        let scale = det(m).abs().sqrt();
        if scale == 0.0 || !scale.is_finite() {
            return None;
        }
        if !is_similarity(m) {
            self.report.add(Kind::SkewedStroke, id);
        }
        if s.dasharray().is_some() {
            self.report.add(Kind::Dash, id);
        }
        let join = match s.linejoin() {
            usvg::LineJoin::Miter => StrokeJoin::Miter,
            usvg::LineJoin::MiterClip => {
                self.report.add(Kind::Join, id);
                StrokeJoin::Miter
            }
            usvg::LineJoin::Round => StrokeJoin::Round,
            usvg::LineJoin::Bevel => StrokeJoin::Bevel,
        };
        let cap = match s.linecap() {
            usvg::LineCap::Butt => StrokeCap::Butt,
            usvg::LineCap::Round => StrokeCap::Round,
            usvg::LineCap::Square => StrokeCap::Square,
        };
        let kind = self.paint(s.paint(), s.opacity().get(), m, id)?;
        Some(Paint {
            kind,
            stroke: Some(StrokeStyle {
                width: s.width().get() * scale,
                cap,
                join,
                miter_limit: s.miterlimit().get(),
            }),
        })
    }

    /// A paint in node space (`m` maps the path's space into it).
    fn paint(&mut self, p: &usvg::Paint, opacity: f32, m: &Mat2D, id: &str) -> Option<PaintKind> {
        match p {
            usvg::Paint::Color(c) => Some(PaintKind::Solid(rgba(*c, opacity))),
            usvg::Paint::LinearGradient(g) => {
                self.spread(g, id);
                let stops = stops(g, opacity);
                let a = *m * mat(g.transform());
                let (p1, p2) = ([g.x1(), g.y1()], [g.x2(), g.y2()]);
                let d = [p2[0] - p1[0], p2[1] - p1[1]];
                let dd = d[0] * d[0] + d[1] * d[1];
                let (Some(inv), true) = (a.invert(), dd > 0.0) else {
                    // A degenerate gradient paints its last stop.
                    return stops.last().map(|s| PaintKind::Solid(s.color));
                };
                // The gradient parameter t(q) = ((A⁻¹q − p1)·d)/|d|² is
                // affine in q; its gradient is n = A⁻ᵀd/|d|², so t = 1 at
                // start + n/|n|².
                let n = [
                    (inv.a * d[0] + inv.b * d[1]) / dd,
                    (inv.c * d[0] + inv.d * d[1]) / dd,
                ];
                let nn = n[0] * n[0] + n[1] * n[1];
                let start = apply(&a, p1);
                let end = [start[0] + n[0] / nn, start[1] + n[1] / nn];
                Some(PaintKind::Linear { start, end, stops })
            }
            usvg::Paint::RadialGradient(g) => {
                self.spread(g, id);
                let a = *m * mat(g.transform());
                let r = g.r().get();
                if !is_similarity(&a) {
                    self.report.add(Kind::RadialShape, id);
                }
                let focal = (g.fx() - g.cx()).hypot(g.fy() - g.cy()) > EPS * r.max(1.0)
                    || g.fr().get() > 0.0;
                if focal {
                    self.report.add(Kind::RadialFocal, id);
                }
                Some(PaintKind::Radial {
                    center: apply(&a, [g.cx(), g.cy()]),
                    radius: r * det(&a).abs().sqrt(),
                    stops: stops(g, opacity),
                })
            }
            usvg::Paint::Pattern(_) => {
                self.report.add(Kind::Pattern, id);
                None
            }
        }
    }

    fn spread(&mut self, g: &usvg::BaseGradient, id: &str) {
        if g.spread_method() != usvg::SpreadMethod::Pad {
            self.report.add(Kind::Spread, id);
        }
    }

    /// A `clipPath` as clip shapes: its own shapes merged into one, then
    /// the clip path on the `clipPath` itself (clip siblings intersect).
    fn clip_path(&mut self, clip: &usvg::ClipPath, m: Mat2D) -> Vec<(ClipShape, String)> {
        let mut shapes = Vec::new();
        self.clip_shapes(clip.root(), m * mat(clip.transform()), &mut shapes);
        let id = self.source_id(clip.id());
        let mut out = vec![(self.merge(shapes, &id), id)];
        if let Some(nested) = clip.clip_path() {
            out.extend(self.clip_path(nested, m));
        }
        out
    }

    fn clip_shapes(&mut self, g: &usvg::Group, m: Mat2D, out: &mut Vec<(Vec<Contour>, FillRule)>) {
        let m = m * mat(g.transform());
        if g.clip_path().is_some() {
            self.report.add(Kind::ClipChild, report_id(g));
        }
        for child in g.children() {
            match child {
                usvg::Node::Group(c) => self.clip_shapes(c, m, out),
                usvg::Node::Path(p) if p.is_visible() => {
                    let rule = p.fill().map_or(FillRule::Nonzero, |f| rule(f.rule()));
                    out.push((contours(p.data(), &m), rule));
                }
                _ => {}
            }
        }
    }

    /// Several clip shapes as one `nonzero` path: each shape is turned to
    /// wind positively, so the union is exact unless overlapping shapes have
    /// holes (reported).
    fn merge(&mut self, mut shapes: Vec<(Vec<Contour>, FillRule)>, id: &str) -> ClipShape {
        shapes.retain(|(c, _)| !c.is_empty());
        if shapes.len() <= 1 {
            return shapes.pop();
        }
        let bounds: Vec<Option<Rect>> = shapes.iter().map(|(c, _)| contour_bounds(c)).collect();
        let overlap = |i: usize, j: usize| match (bounds[i], bounds[j]) {
            (Some(a), Some(b)) => {
                a.min[0] < b.max[0]
                    && b.min[0] < a.max[0]
                    && a.min[1] < b.max[1]
                    && b.min[1] < a.max[1]
            }
            _ => false,
        };
        let approximate = (0..shapes.len()).any(|i| {
            (i + 1..shapes.len())
                .any(|j| overlap(i, j) && (shapes[i].0.len() > 1 || shapes[j].0.len() > 1))
        });
        if approximate {
            self.report.add(Kind::ClipUnion, id);
        }
        let mut merged = Vec::new();
        for (mut contours, _) in shapes {
            if contours.iter().map(signed_area).sum::<f32>() < 0.0 {
                contours.iter_mut().for_each(reverse);
            }
            merged.extend(contours);
        }
        Some((merged, FillRule::Nonzero))
    }

    /// A mask that equals a clip (only opaque solid fills; white ones for a
    /// luminance mask), as its shapes plus its region rectangle. `None` for
    /// any other mask.
    fn mask(&mut self, mask: &usvg::Mask, m: Mat2D) -> Option<Vec<(ClipShape, String)>> {
        if mask.mask().is_some() {
            return None;
        }
        let mut shapes = Vec::new();
        if !opaque_shapes(mask.root(), m, mask.kind(), &mut shapes) {
            return None;
        }
        let id = self.source_id(mask.id());
        let shape = self.merge(shapes, &id);
        let r = mask.rect();
        let corners = [
            [r.left(), r.top()],
            [r.right(), r.top()],
            [r.right(), r.bottom()],
            [r.left(), r.bottom()],
        ];
        let rect = Contour {
            closed: true,
            vertices: corners
                .iter()
                .map(|&p| {
                    let [x, y] = apply(&m, p);
                    Vertex::at(x, y)
                })
                .collect(),
        };
        let region = if id.is_empty() {
            id.clone()
        } else {
            format!("{id} region")
        };
        Some(vec![
            (shape, id),
            (Some((vec![rect], FillRule::Nonzero)), region),
        ])
    }
}

/// Collects a mask's shapes when the mask equals a clip.
fn opaque_shapes(
    g: &usvg::Group,
    m: Mat2D,
    kind: usvg::MaskType,
    out: &mut Vec<(Vec<Contour>, FillRule)>,
) -> bool {
    let m = m * mat(g.transform());
    if g.opacity().get() != 1.0
        || g.clip_path().is_some()
        || g.mask().is_some()
        || !g.filters().is_empty()
        || g.blend_mode() != usvg::BlendMode::Normal
    {
        return false;
    }
    for child in g.children() {
        match child {
            usvg::Node::Group(c) => {
                if !opaque_shapes(c, m, kind, out) {
                    return false;
                }
            }
            usvg::Node::Path(p) => {
                if !p.is_visible() {
                    continue;
                }
                if p.stroke().is_some() {
                    return false;
                }
                let Some(fill) = p.fill() else { continue };
                let usvg::Paint::Color(c) = fill.paint() else {
                    return false;
                };
                let white = c.red == 255 && c.green == 255 && c.blue == 255;
                if fill.opacity().get() != 1.0 || (kind == usvg::MaskType::Luminance && !white) {
                    return false;
                }
                out.push((contours(p.data(), &m), rule(fill.rule())));
            }
            usvg::Node::Image(_) | usvg::Node::Text(_) => return false,
        }
    }
    true
}

fn rule(r: usvg::FillRule) -> FillRule {
    match r {
        usvg::FillRule::NonZero => FillRule::Nonzero,
        usvg::FillRule::EvenOdd => FillRule::Evenodd,
    }
}

fn rgba(c: usvg::Color, opacity: f32) -> Rgba8 {
    let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba8([c.red, c.green, c.blue, a])
}

/// Stops with offsets clamped to increase, colors multiplied by the paint's
/// opacity.
fn stops(g: &usvg::BaseGradient, opacity: f32) -> Vec<Stop> {
    let mut previous = 0.0f32;
    g.stops()
        .iter()
        .map(|s| {
            let offset = s.offset().get().clamp(previous, 1.0);
            previous = offset;
            Stop {
                offset,
                color: rgba(s.color(), s.opacity().get() * opacity),
            }
        })
        .collect()
}

/// A path's contours in node space: quadratics raised to cubics (exact),
/// contours with fewer than two points dropped, handle modes inferred.
pub(crate) fn contours(path: &usvg::tiny_skia_path::Path, m: &Mat2D) -> Vec<Contour> {
    let mut data = PathData::default();
    let p = |pt: usvg::tiny_skia_path::Point| apply(m, [pt.x, pt.y]);
    let mut last = [0.0f32; 2];
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(a) => {
                data.move_to(p(a));
                last = [a.x, a.y];
            }
            PathSegment::LineTo(a) => {
                data.line_to(p(a));
                last = [a.x, a.y];
            }
            PathSegment::QuadTo(c, a) => {
                let c1 = [
                    last[0] + 2.0 / 3.0 * (c.x - last[0]),
                    last[1] + 2.0 / 3.0 * (c.y - last[1]),
                ];
                let c2 = [a.x + 2.0 / 3.0 * (c.x - a.x), a.y + 2.0 / 3.0 * (c.y - a.y)];
                data.cubic_to(apply(m, c1), apply(m, c2), p(a));
                last = [a.x, a.y];
            }
            PathSegment::CubicTo(c1, c2, a) => {
                data.cubic_to(p(c1), p(c2), p(a));
                last = [a.x, a.y];
            }
            PathSegment::Close => data.close(),
        }
    }
    let mut out = contours_from_path(&data);
    out.retain(|c| c.vertices.len() >= 2);
    out
}

fn contour_bounds(contours: &[Contour]) -> Option<Rect> {
    Rect::from_points(contours.iter().flat_map(|c| {
        c.vertices.iter().flat_map(|v| {
            [
                Some([v.x, v.y]),
                v.in_handle.map(|h| [v.x + h[0], v.y + h[1]]),
                v.out_handle.map(|h| [v.x + h[0], v.y + h[1]]),
            ]
            .into_iter()
            .flatten()
        })
    }))
}

/// Signed area of a contour (implicitly closed), positive when clockwise on
/// screen (y down), from 16 samples per segment.
pub(crate) fn signed_area(c: &Contour) -> f32 {
    let mut points = Vec::new();
    for seg in 0..segment_count(c) {
        let [p0, p1, p2, p3] = segment_points(c, seg);
        for i in 0..16 {
            let t = i as f32 / 16.0;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            points.push([
                w[0] * p0[0] + w[1] * p1[0] + w[2] * p2[0] + w[3] * p3[0],
                w[0] * p0[1] + w[1] * p1[1] + w[2] * p2[1] + w[3] * p3[1],
            ]);
        }
    }
    if !c.closed {
        if let Some(v) = c.vertices.last() {
            points.push([v.x, v.y]);
        }
    }
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        / 2.0
}

/// A group with nothing but a transform: no ID, name, opacity, clip or
/// hidden flag.
fn plain_group(n: &ClipNode) -> bool {
    n.data.is_group()
        && n.data.id.is_empty()
        && n.data.name.is_none()
        && n.data.opacity == 1.0
        && !n.data.hidden
        && !n.children.first().is_some_and(|c| c.data.clip)
}

/// Folds the groups `usvg` makes for a shape's own transform or opacity
/// into the shape (bottom-up): an anonymous group with one child that is
/// not a clip. Opacity folds into a group or a single-paint shape only (a
/// group composites fill and stroke together).
fn fold(n: &mut ClipNode) {
    for child in &mut n.children {
        fold(child);
        let foldable = child.data.is_group()
            && child.data.id.is_empty()
            && child.data.name.is_none()
            && !child.data.hidden
            && child.children.len() == 1
            && !child.children[0].data.clip;
        if !foldable {
            continue;
        }
        let only = &child.children[0];
        let paints = only.data.fills.len() + only.data.strokes.len();
        if child.data.opacity != 1.0 && !only.data.is_group() && paints > 1 {
            continue;
        }
        let m = transform_matrix(&child.data.transform) * transform_matrix(&only.data.transform);
        let Some(t) = decompose(&m, [0.0, 0.0]) else {
            continue;
        };
        let opacity = child.data.opacity;
        let mut only = child.children.pop().expect("one child");
        only.data.transform = t;
        only.data.opacity *= opacity;
        *child = only;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    /// The SVG parameter of a linear gradient at q.
    fn t_svg(a: &Mat2D, p1: [f32; 2], p2: [f32; 2], q: [f32; 2]) -> f32 {
        let inv = a.invert().unwrap();
        let g = apply(&inv, q);
        let d = [p2[0] - p1[0], p2[1] - p1[1]];
        ((g[0] - p1[0]) * d[0] + (g[1] - p1[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1])
    }

    fn t_ours(start: [f32; 2], end: [f32; 2], q: [f32; 2]) -> f32 {
        let d = [end[0] - start[0], end[1] - start[1]];
        ((q[0] - start[0]) * d[0] + (q[1] - start[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1])
    }

    #[test]
    fn linear_gradients_convert_exactly_under_skew() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <linearGradient id="g" gradientUnits="userSpaceOnUse" x1="10" y1="20" x2="60" y2="35"
                gradientTransform="matrix(1.5 0.4 0.7 0.8 5 -3)">
              <stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/>
            </linearGradient>
            <rect id="r" width="100" height="100" fill="url(#g)"/></svg>"#;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
        let usvg::Node::Path(p) = &tree.root().children()[0] else {
            panic!("a path")
        };
        let usvg::Paint::LinearGradient(g) = p.fill().unwrap().paint() else {
            panic!("a linear gradient")
        };
        let a = mat(g.transform());
        let mut m = Mapper::default();
        let Some(PaintKind::Linear { start, end, .. }) =
            m.paint(p.fill().unwrap().paint(), 1.0, &Mat2D::IDENTITY, "r")
        else {
            panic!("linear")
        };
        for q in [[0.0, 0.0], [37.0, 81.0], [100.0, 12.0], [-20.0, 140.0]] {
            let (want, got) = (
                t_svg(&a, [g.x1(), g.y1()], [g.x2(), g.y2()], q),
                t_ours(start, end, q),
            );
            assert!((want - got).abs() < 1e-4, "{q:?}: {want} vs {got}");
        }
        assert!(m.report.items().is_empty());
    }

    #[test]
    fn radial_gradients_under_stretch_keep_their_area() {
        let mut m = Mapper::default();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <radialGradient id="g" gradientUnits="userSpaceOnUse" cx="50" cy="40" r="10" fx="52"
                gradientTransform="scale(4 1)">
              <stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/>
            </radialGradient>
            <rect id="r" width="100" height="100" fill="url(#g)"/></svg>"#;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
        let usvg::Node::Path(p) = &tree.root().children()[0] else {
            panic!("a path")
        };
        let Some(PaintKind::Radial { center, radius, .. }) =
            m.paint(p.fill().unwrap().paint(), 1.0, &Mat2D::IDENTITY, "r")
        else {
            panic!("radial")
        };
        assert!(close(center, [200.0, 40.0]));
        assert!((radius - 20.0).abs() < 1e-4);
        let kinds: Vec<Kind> = m.report.items().iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [Kind::RadialShape, Kind::RadialFocal]);
    }

    #[test]
    fn similarity_checks() {
        assert!(is_similarity(&Mat2D::rotate(0.7)));
        assert!(is_similarity(
            &(Mat2D::scale(2.0, -2.0) * Mat2D::rotate(0.3))
        ));
        assert!(!is_similarity(&Mat2D::scale(2.0, 1.0)));
        let skew = Mat2D {
            c: 0.5,
            ..Mat2D::IDENTITY
        };
        assert!(!is_similarity(&skew));
    }

    fn square(x: f32, y: f32, s: f32, clockwise: bool) -> Contour {
        let mut c = Contour {
            closed: true,
            vertices: vec![
                Vertex::at(x, y),
                Vertex::at(x + s, y),
                Vertex::at(x + s, y + s),
                Vertex::at(x, y + s),
            ],
        };
        if !clockwise {
            reverse(&mut c);
        }
        c
    }

    #[test]
    fn signed_area_has_the_winding_sign() {
        assert!((signed_area(&square(0.0, 0.0, 10.0, true)) - 100.0).abs() < 1e-3);
        assert!((signed_area(&square(0.0, 0.0, 10.0, false)) + 100.0).abs() < 1e-3);
    }

    #[test]
    fn clip_union_turns_shapes_positive_and_reports_overlapping_holes() {
        let mut m = Mapper::default();
        // Two squares wound in opposite directions, apart: exact.
        let (merged, rule) = m
            .merge(
                vec![
                    (vec![square(0.0, 0.0, 10.0, true)], FillRule::Nonzero),
                    (vec![square(20.0, 0.0, 10.0, false)], FillRule::Evenodd),
                ],
                "c",
            )
            .unwrap();
        assert_eq!(rule, FillRule::Nonzero);
        assert!(merged.iter().all(|c| signed_area(c) > 0.0));
        assert!(m.report.items().is_empty());
        // A ring overlapping a square: approximated.
        m.merge(
            vec![
                (
                    vec![square(0.0, 0.0, 10.0, true), square(3.0, 3.0, 4.0, false)],
                    FillRule::Nonzero,
                ),
                (vec![square(5.0, 5.0, 10.0, true)], FillRule::Nonzero),
            ],
            "c2",
        );
        let items = m.report.items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, Kind::ClipUnion);
        assert_eq!(items[0].ids, ["c2"]);
        // One shape keeps its rule.
        let single = m
            .merge(
                vec![(vec![square(0.0, 0.0, 1.0, false)], FillRule::Evenodd)],
                "c3",
            )
            .unwrap();
        assert_eq!(single.1, FillRule::Evenodd);
    }

    #[test]
    fn quadratics_become_exact_cubics_and_closing_points_merge() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <path d="M0 0 Q 30 60 60 0 L 0 0 Z M 5 5 Z" fill="red"/></svg>"#;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
        let usvg::Node::Path(p) = &tree.root().children()[0] else {
            panic!("a path")
        };
        let c = contours(p.data(), &Mat2D::IDENTITY);
        assert_eq!(c.len(), 1, "the single-point contour is dropped");
        assert!(c[0].closed);
        assert_eq!(
            c[0].vertices.len(),
            2,
            "the closing point merges into the start"
        );
        let v = &c[0].vertices;
        assert!(close(v[0].out_handle.unwrap(), [20.0, 40.0]));
        assert!(close(v[1].in_handle.unwrap(), [-20.0, 40.0]));
    }
}
