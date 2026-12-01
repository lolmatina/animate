//! Rectangle and ellipse tools: drag from corner to corner (Shift: square or
//! circle, Alt: from the center); a click makes a 100 × 100 shape. The shape
//! is previewed in the overlay and added in one step on release.

use animate_core::{Mat2D, Shape};
use animate_geometry::{Rect, build_path};

use super::{ACCENT, DRAG_THRESHOLD, Drag, Pointer, Tool, Workspace, dist, stroke};
use crate::{
    Selection,
    geom::map_path,
    model::*,
    snap::{SnapMark, Snapper},
};

/// Size of a shape made by a click.
const CLICK_SIZE: f32 = 100.0;
/// Fill of new shapes.
pub const SHAPE_FILL: Rgba8 = Rgba8([0xD9, 0xD9, 0xD9, 0xFF]);

pub(crate) struct DrawDrag {
    ellipse: bool,
    artboard: ArtboardKey,
    /// Canvas points.
    start: [f32; 2],
    current: [f32; 2],
    /// Screen point of the press.
    press: [f32; 2],
    dragged: bool,
    shift: bool,
    alt: bool,
    snap: Option<Box<Snapper>>,
}

impl DrawDrag {
    /// The shape's box in canvas coordinates.
    fn rect(&self) -> Rect {
        if !self.dragged {
            let [x, y] = self.start;
            return Rect::new(x, y, x + CLICK_SIZE, y + CLICK_SIZE);
        }
        let mut d = [
            self.current[0] - self.start[0],
            self.current[1] - self.start[1],
        ];
        if self.shift {
            let s = d[0].abs().max(d[1].abs());
            d = [s.copysign(d[0]), s.copysign(d[1])];
        }
        let [x, y] = self.start;
        if self.alt {
            Rect::new(
                x - d[0].abs(),
                y - d[1].abs(),
                x + d[0].abs(),
                y + d[1].abs(),
            )
        } else {
            Rect::new(
                x.min(x + d[0]),
                y.min(y + d[1]),
                x.max(x + d[0]),
                y.max(y + d[1]),
            )
        }
    }

    fn shape(&self, r: &Rect) -> Shape {
        let (w, h) = (r.width(), r.height());
        if self.ellipse {
            Shape::Ellipse { w, h }
        } else {
            Shape::Rect { w, h, r: 0.0 }
        }
    }
}

impl Workspace {
    pub(super) fn draw_press(&mut self, p: Pointer) -> Option<Drag> {
        let raw = self.camera.to_canvas(p.pos());
        let Some(artboard) = self.artboard_at(raw) else {
            self.say("Draw inside an artboard");
            return None;
        };
        let snap = (!p.ctrl).then(|| {
            let mut s = self.snapper(&[], None);
            if let Some(a) = self.editor.doc().artboard(artboard) {
                s.set_origin(a.data.position);
            }
            s
        });
        let mut marks = Vec::new();
        let start = snap.as_ref().map_or(raw, |s| s.snap_point(raw, &mut marks));
        self.snap_marks = marks;
        self.needs_render = true;
        Some(Drag::Draw(DrawDrag {
            ellipse: self.tool == Tool::Ellipse,
            artboard,
            start,
            current: start,
            press: p.pos(),
            dragged: false,
            shift: p.shift,
            alt: p.alt,
            snap,
        }))
    }

    pub(super) fn draw_drag(
        &mut self,
        mut d: DrawDrag,
        p: Pointer,
        marks: &mut Vec<SnapMark>,
    ) -> DrawDrag {
        d.dragged |= dist(d.press, p.pos()) >= DRAG_THRESHOLD;
        let raw = self.camera.to_canvas(p.pos());
        d.current = match (&d.snap, p.ctrl) {
            (Some(s), false) => s.snap_point(raw, marks),
            _ => raw,
        };
        d.shift = p.shift;
        d.alt = p.alt;
        d
    }

    pub(super) fn draw_finish(&mut self, d: DrawDrag) {
        let r = d.rect();
        let Some(artboard) = self.editor.doc().artboard(d.artboard) else {
            return;
        };
        let [ax, ay] = artboard.data.position;
        let geometry = match d.shape(&r) {
            Shape::Ellipse { w, h } => Geometry::Ellipse { w, h },
            _ => Geometry::Rect {
                w: r.width(),
                h: r.height(),
                r: 0.0,
            },
        };
        let mut data = NodeData::new("", geometry);
        data.transform.x = (r.min[0] + r.max[0]) / 2.0 - ax;
        data.transform.y = (r.min[1] + r.max[1]) / 2.0 - ay;
        data.fills = vec![Paint::solid(SHAPE_FILL)];
        let label = if d.ellipse {
            "Draw ellipse"
        } else {
            "Draw rectangle"
        };
        let result = self.editor.apply(label, |tx| {
            let index = tx
                .doc()
                .artboard(d.artboard)
                .map_or(0, |a| a.children.len());
            let key = tx.add_node(d.artboard, None, index, data)?;
            tx.selection = Selection::nodes(vec![key]);
            Ok(())
        });
        if self.report(result).is_some() {
            self.tool = Tool::Select;
            self.mark_view_changed();
        }
    }

    pub(super) fn draw_overlay(&self, items: &mut Vec<super::OverlayItem>) {
        let Some(Drag::Draw(d)) = &self.drag else {
            return;
        };
        if !d.dragged {
            return;
        }
        let r = d.rect();
        let center = [(r.min[0] + r.max[0]) / 2.0, (r.min[1] + r.max[1]) / 2.0];
        let Some(path) = build_path(&d.shape(&r)) else {
            return;
        };
        let m = self.camera.matrix() * Mat2D::translate(center[0], center[1]);
        let path = map_path(&path, &m);
        items.push(super::OverlayItem {
            path: path.clone(),
            fill: Some(SHAPE_FILL),
            stroke: None,
        });
        items.push(stroke(path, ACCENT, 1.0));
    }
}
