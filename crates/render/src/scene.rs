//! Walks an instance in paint order and issues draw calls.

use std::rc::Rc;

use animate_core::{
    Artboard, Color, Instance, Mat2D, NodeId, NodeProp, Paint, PaintKind, StrokeCap, StrokeJoin,
};
use animate_geometry::{PathData, Rect, build_path};

use crate::{PathId, Renderer};

/// The per-renderer resources of one artboard: its paths, created once and
/// shared by every instance of that artboard drawn with this renderer.
pub struct Scene {
    artboard: Rc<Artboard>,
    paths: Vec<Option<PathId>>,
    /// Local path bounds, without stroke width.
    bounds: Vec<Option<Rect>>,
    /// Number of paints in each node's subtree, the node's own included.
    subtree_paints: Vec<u32>,
    background: PathId,
    /// Open subtrees during a draw: (subtree end, uses a layer, opacity
    /// inherited by children). Kept to avoid allocating per frame.
    stack: Vec<(u32, bool, f32)>,
}

impl Scene {
    pub fn new(renderer: &mut impl Renderer, artboard: Rc<Artboard>) -> Self {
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
        // before its parent.
        for i in (0..n).rev() {
            let range = nodes.paints[i];
            subtree_paints[i] += range.fills + range.strokes;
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
            paths,
            bounds,
            subtree_paints,
            background,
            stack: Vec::with_capacity(n),
            artboard,
        }
    }

    pub fn artboard(&self) -> &Rc<Artboard> {
        &self.artboard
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
    pub fn draw(
        &mut self,
        renderer: &mut impl Renderer,
        instance: &Instance,
        view: &Mat2D,
        width: u32,
        height: u32,
    ) {
        debug_assert!(Rc::ptr_eq(instance.artboard(), &self.artboard));
        let artboard = Rc::clone(&self.artboard);
        let nodes = &artboard.nodes;
        let surface = Rect::new(0.0, 0.0, width as f32, height as f32);

        renderer.begin_frame(width, height);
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
            while self
                .stack
                .last()
                .is_some_and(|&(end, ..)| end as usize <= i)
            {
                if let Some((_, true, _)) = self.stack.pop() {
                    renderer.pop_layer();
                }
            }
            let node = NodeId(i as u32);
            let end = nodes.subtree_end[i];
            let inherited = self.stack.last().map_or(1.0, |&(.., opacity)| opacity);
            let own = instance.prop(node, NodeProp::Opacity);
            let mut opacity = inherited * own;
            if opacity <= 0.0 {
                i = end as usize;
                continue;
            }

            let layer = own < 1.0 && self.subtree_paints[i] >= 2;
            if layer {
                let bounds = self
                    .subtree_bounds(instance, view, i, end as usize)
                    .map(|b| b.round_out().intersect(&surface));
                match bounds {
                    Some(bounds) if !bounds.is_empty() => {
                        renderer.push_layer(bounds, opacity);
                        opacity = 1.0;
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
            self.stack.push((end, layer, opacity));
            i += 1;
        }
        while let Some((_, layer, _)) = self.stack.pop() {
            if layer {
                renderer.pop_layer();
            }
        }
        renderer.end_frame();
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
            let range = self.artboard.nodes.paints[j];
            if range.fills + range.strokes == 0 {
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
