//! Walks an instance in paint order and issues draw calls.

use animate_core::{
    Artboard, Color, Instance, Mat2D, NodeId, NodeProp, Paint, PaintKind, Shape, StrokeCap,
    StrokeJoin,
};
use animate_geometry::{PathData, Rect, build_path};

use crate::{PathId, Renderer};

/// The per-renderer resources of one artboard: its paths, created once and
/// shared by every instance of that artboard drawn with this renderer.
///
/// The scene does not keep the template: drawing reads it from the instance,
/// which must have the layout the scene was built for (same nodes, parents,
/// paint ranges and clips, same artboard size). Base values may differ, so an
/// editor can patch the template in place without rebuilding the scene.
pub struct Scene {
    /// Node count of the template the scene was built for.
    nodes: usize,
    paths: Vec<Option<PathId>>,
    /// Local path bounds, without stroke width.
    bounds: Vec<Option<Rect>>,
    /// Number of paints in each node's subtree, the node's own included.
    subtree_paints: Vec<u32>,
    background: PathId,
    /// Open ranges during a draw. Kept to avoid allocating per frame.
    stack: Vec<Open>,
}

/// A range opened during a draw: a node's subtree, or the siblings a clip
/// node applies to.
#[derive(Clone, Copy)]
struct Open {
    /// Exclusive end of the range.
    end: u32,
    kind: OpenKind,
    /// Opacity inherited by the nodes in the range.
    opacity: f32,
    /// Device-space bounds of the clip in effect in the range (whole pixels).
    clip: Rect,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenKind {
    Subtree,
    Layer,
    Clip,
}

impl Scene {
    pub fn new(renderer: &mut impl Renderer, artboard: &Artboard) -> Self {
        let nodes = &artboard.nodes;
        let n = nodes.len();
        let mut paths = Vec::with_capacity(n);
        let mut bounds = Vec::with_capacity(n);
        for shape in &nodes.shape {
            let path = build_path(shape).filter(|p| !p.is_empty());
            bounds.push(path.as_ref().and_then(PathData::bounds));
            paths.push(path.map(|p| renderer.create_path(&p)));
        }

        let mut subtree_paints = vec![0u32; n];
        // Children come after parents, so a reverse sweep sees every child
        // before its parent. Clip shapes are not painted.
        for i in (0..n).rev() {
            let range = nodes.paints[i];
            if !nodes.clip[i] {
                subtree_paints[i] += range.fills + range.strokes;
            }
            if let Some(parent) = nodes.parent[i] {
                subtree_paints[parent.index()] += subtree_paints[i];
            }
        }

        let background = renderer.create_path(&PathData::rect(Rect::new(
            0.0,
            0.0,
            artboard.width,
            artboard.height,
        )));

        Self {
            nodes: n,
            paths,
            bounds,
            subtree_paints,
            background,
            stack: Vec::with_capacity(n),
        }
    }

    /// Rebuilds one node's path after its geometry changed (same node, same
    /// layout otherwise).
    pub fn replace_path(&mut self, renderer: &mut impl Renderer, node: NodeId, shape: &Shape) {
        let i = node.index();
        if let Some(old) = self.paths[i].take() {
            renderer.delete_path(old);
        }
        let path = build_path(shape).filter(|p| !p.is_empty());
        self.bounds[i] = path.as_ref().and_then(PathData::bounds);
        self.paths[i] = path.map(|p| renderer.create_path(&p));
    }

    /// The local bounds of a node's path (control points, no stroke), if it
    /// has one.
    pub fn path_bounds(&self, node: NodeId) -> Option<Rect> {
        self.bounds.get(node.index()).copied().flatten()
    }

    /// Releases the renderer resources.
    pub fn destroy(self, renderer: &mut impl Renderer) {
        for path in self.paths.into_iter().flatten() {
            renderer.delete_path(path);
        }
        renderer.delete_path(self.background);
    }

    /// Draws one frame of `instance` (which must be an instance of this
    /// scene's artboard). `view` maps artboard coordinates to device pixels
    /// on a `width` x `height` surface.
    ///
    /// Group opacity uses layer semantics: a node with opacity below 1 whose
    /// subtree has two or more paints is drawn into an offscreen layer and
    /// composited once. With fewer paints, multiplying the opacity into the
    /// paint gives the same result without a layer.
    ///
    /// Everything is clipped to the artboard bounds. A clip node is not
    /// painted; it clips its later siblings (see [`animate_core::Nodes::clip`]).
    pub fn draw(
        &mut self,
        renderer: &mut impl Renderer,
        instance: &Instance,
        view: &Mat2D,
        width: u32,
        height: u32,
    ) {
        renderer.begin_frame(width, height);
        self.draw_into(
            renderer,
            instance,
            view,
            Rect::new(0.0, 0.0, width as f32, height as f32),
        );
        renderer.end_frame();
    }

    /// Like [`Scene::draw`], inside a frame the caller began (to draw several
    /// artboards and more on one surface). `surface` is the frame's bounds.
    pub fn draw_into(
        &mut self,
        renderer: &mut impl Renderer,
        instance: &Instance,
        view: &Mat2D,
        surface: Rect,
    ) {
        let artboard = instance.artboard().clone();
        debug_assert_eq!(
            artboard.nodes.len(),
            self.nodes,
            "scene built for another layout"
        );
        let nodes = &artboard.nodes;

        let artboard_clip = Rect::new(0.0, 0.0, artboard.width, artboard.height)
            .transform(view)
            .round_out()
            .intersect(&surface);
        if artboard_clip.is_empty() {
            return;
        }
        renderer.push_clip(self.background, view);
        if let Some(color) = artboard.background {
            let paint = Paint {
                kind: PaintKind::Solid(color),
                stroke: None,
            };
            renderer.draw_path(self.background, view, &paint, &[], 1.0);
        }

        self.stack.clear();
        let mut i = 0;
        while i < nodes.len() {
            self.close(renderer, i as u32);
            let node = NodeId(i as u32);
            let (inherited, clip) = self
                .stack
                .last()
                .map_or((1.0, artboard_clip), |open| (open.opacity, open.clip));

            if nodes.clip[i] {
                // Applies to the rest of the parent's subtree. Opacity and
                // paints of the clip shape itself are ignored.
                let end = nodes.clip_end(node);
                let transform = *view * instance.world_transform(node);
                let device = self.bounds[i]
                    .map(|local| local.transform(&transform).round_out().intersect(&clip));
                match (self.paths[i], device) {
                    (Some(path), Some(device)) if !device.is_empty() => {
                        renderer.push_clip(path, &transform);
                        self.stack.push(Open {
                            end,
                            kind: OpenKind::Clip,
                            opacity: inherited,
                            clip: device,
                        });
                        i += 1;
                    }
                    // Clipped to nothing: skip everything it applies to.
                    _ => i = end as usize,
                }
                continue;
            }

            let end = nodes.subtree_end[i];
            let own = instance.prop(node, NodeProp::Opacity);
            let mut opacity = inherited * own;
            if opacity <= 0.0 {
                i = end as usize;
                continue;
            }

            let mut kind = OpenKind::Subtree;
            if own < 1.0 && self.subtree_paints[i] >= 2 {
                let bounds = self
                    .subtree_bounds(instance, view, i, end as usize)
                    .map(|b| b.round_out().intersect(&clip));
                match bounds {
                    Some(bounds) if !bounds.is_empty() => {
                        renderer.push_layer(bounds, opacity);
                        opacity = 1.0;
                        kind = OpenKind::Layer;
                    }
                    // Nothing of this subtree is visible.
                    _ => {
                        i = end as usize;
                        continue;
                    }
                }
            }

            if let Some(path) = self.paths[i] {
                let transform = *view * instance.world_transform(node);
                let range = nodes.paints[i];
                for p in range.fills().chain(range.strokes()) {
                    let paint = &instance.paints()[p];
                    let stops = match paint.kind {
                        PaintKind::Solid(_) => &[][..],
                        PaintKind::Linear { stops, .. } | PaintKind::Radial { stops, .. } => {
                            &instance.stops()[stops.range()]
                        }
                    };
                    renderer.draw_path(path, &transform, paint, stops, opacity);
                }
            }
            self.stack.push(Open {
                end,
                kind,
                opacity,
                clip,
            });
            i += 1;
        }
        self.close(renderer, u32::MAX);
        renderer.pop_clip();
    }

    /// Closes every open range that ends at or before node `i`.
    fn close(&mut self, renderer: &mut impl Renderer, i: u32) {
        while let Some(open) = self.stack.last() {
            if open.end > i {
                break;
            }
            match open.kind {
                OpenKind::Subtree => {}
                OpenKind::Layer => renderer.pop_layer(),
                OpenKind::Clip => renderer.pop_clip(),
            }
            self.stack.pop();
        }
    }

    /// Device-space bounds of everything drawn in nodes `start..end`.
    fn subtree_bounds(
        &self,
        instance: &Instance,
        view: &Mat2D,
        start: usize,
        end: usize,
    ) -> Option<Rect> {
        let mut total: Option<Rect> = None;
        for j in start..end {
            let Some(local) = self.bounds[j] else {
                continue;
            };
            let nodes = &instance.artboard().nodes;
            let range = nodes.paints[j];
            if range.fills + range.strokes == 0 || nodes.clip[j] {
                continue;
            }
            let outset = instance.paints()[range.strokes()]
                .iter()
                .filter_map(stroke_outset)
                .fold(0.0, f32::max);
            let transform = *view * instance.world_transform(NodeId(j as u32));
            let rect = local.outset(outset).transform(&transform);
            total = Some(total.map_or(rect, |t| t.union(&rect)));
        }
        // One extra pixel for anti-aliasing.
        total.map(|t| t.outset(1.0))
    }
}

/// How far a stroke can reach outside the path's control-point bounds.
fn stroke_outset(paint: &Paint) -> Option<f32> {
    let stroke = paint.stroke?;
    let half = stroke.width / 2.0;
    let mut factor: f32 = 1.0;
    if stroke.join == StrokeJoin::Miter {
        factor = factor.max(stroke.miter_limit);
    }
    if stroke.cap == StrokeCap::Square {
        factor = factor.max(std::f32::consts::SQRT_2);
    }
    Some(half * factor)
}

/// Premultiplies a straight-alpha color, scaled by `opacity`.
pub(crate) fn premultiply(c: Color, opacity: f32) -> [f32; 4] {
    let a = c.a * opacity;
    [c.r * a, c.g * a, c.b * a, a]
}
