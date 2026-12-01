//! The pen tool and path edit mode (`docs/design/phase-2-editor.md`,
//! milestone 5 plan).
//!
//! Pen: a click adds a corner point, a drag a smooth one (Alt: only the out
//! handle); clicking the first point closes the contour. With one path
//! selected and no contour open, the pen continues an open contour from an
//! endpoint, removes a point, adds a point on a segment, or starts a new
//! contour in that path. Every click is one undo step; points are previewed
//! in the overlay until the release.
//!
//! Path edit mode (Select tool): vertices are selected and dragged, handles
//! are dragged following their vertex's mode (Alt: detached), a marquee
//! selects vertices.

use animate_core::{Mat2D, StrokeStyle};
use animate_geometry::PathData;

use super::{
    ACCENT, Click, CursorHint, DRAG_THRESHOLD, Drag, HIT_SLOP, OverlayItem, Pointer, WHITE,
    Workspace, dist, marker, rect_of, segment, stroke,
};
use crate::{
    Selection,
    geom::scale_of,
    model::*,
    path::{self, Side},
    snap::{SnapMark, Snapper},
};

/// How close (CSS px) the pointer must come to a point or handle.
const POINT_SLOP: f32 = 6.0;
const VERTEX_SIZE: f32 = 7.0;
const HANDLE_DOT: f32 = 6.0;

/// The pen's open contour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PenState {
    pub node: NodeKey,
    pub contour: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PenAction {
    Append {
        node: NodeKey,
        contour: usize,
    },
    NewContour {
        node: NodeKey,
    },
    NewPath {
        artboard: ArtboardKey,
    },
    Close {
        node: NodeKey,
        contour: usize,
    },
    Continue {
        node: NodeKey,
        contour: usize,
        reverse: bool,
    },
    Insert {
        node: NodeKey,
        contour: usize,
        segment: usize,
        t: f32,
    },
    Remove {
        node: NodeKey,
        vertex: VertexRef,
    },
}

pub(crate) struct PenDrag {
    action: PenAction,
    /// Canvas points: the new point, and where the pointer is.
    start: [f32; 2],
    current: [f32; 2],
    press: [f32; 2],
    dragged: bool,
    alt: bool,
    snap: Option<Box<Snapper>>,
}

pub(crate) struct PointsDrag {
    pub node: NodeKey,
    pub refs: Vec<VertexRef>,
    data: NodeData,
    start: [f32; 2],
    /// Canvas position of the pressed vertex (it snaps).
    anchor: [f32; 2],
    /// Canvas → path space (linear part).
    to_local: Mat2D,
    pub snap: Option<Box<Snapper>>,
}

pub(crate) struct HandleDrag {
    pub node: NodeKey,
    pub vertex: VertexRef,
    side: Side,
    data: NodeData,
    /// Canvas → path space.
    to_local: Mat2D,
    pub snap: Option<Box<Snapper>>,
}

/// `d` turned to the nearest multiple of 45°.
fn constrain(d: [f32; 2]) -> [f32; 2] {
    let len = d[0].hypot(d[1]);
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (d[1].atan2(d[0]) / step).round() * step;
    [len * angle.cos(), len * angle.sin()]
}

fn linear_part(m: &Mat2D) -> Mat2D {
    Mat2D {
        e: 0.0,
        f: 0.0,
        ..*m
    }
}

fn apply_point(m: &Mat2D, p: [f32; 2]) -> [f32; 2] {
    let (x, y) = m.transform_point(p[0], p[1]);
    [x, y]
}

impl Workspace {
    fn contours_of(&self, node: NodeKey) -> Option<&[Contour]> {
        match &self.editor.doc().node(node)?.data.geometry {
            Geometry::Path { contours, .. } => Some(contours),
            _ => None,
        }
    }

    /// The pen's contour, if it is still open in a live path.
    pub(super) fn pen_contour(&self, pen: PenState) -> Option<&Contour> {
        if !self.editor.doc().is_live_node(pen.node) {
            return None;
        }
        self.contours_of(pen.node)?
            .get(pen.contour)
            .filter(|c| !c.closed && !c.vertices.is_empty())
    }

    /// The one selected path, when it can be edited.
    fn selected_path(&self) -> Option<NodeKey> {
        match self.editor.selection().nodes[..] {
            [n] if self.is_path(Some(n)) && !self.locked(n) => Some(n),
            _ => None,
        }
    }

    /// A path's vertex positions on screen.
    fn screen_matrix(&self, node: NodeKey) -> Option<Mat2D> {
        Some(self.camera.matrix() * self.node_matrix(node)?)
    }

    /// The vertex under `pos` (screen).
    pub(super) fn vertex_at(&self, node: NodeKey, pos: [f32; 2]) -> Option<VertexRef> {
        let m = self.screen_matrix(node)?;
        let mut best: Option<(VertexRef, f32)> = None;
        for (ci, c) in self.contours_of(node)?.iter().enumerate() {
            for (i, v) in c.vertices.iter().enumerate() {
                let d = dist(apply_point(&m, v.pos()), pos);
                if d <= POINT_SLOP && best.is_none_or(|(_, b)| d < b) {
                    best = Some((VertexRef::new(ci, i), d));
                }
            }
        }
        best.map(|(r, _)| r)
    }

    /// Handles shown for a path: both handles of each selected vertex (and
    /// of the pen's last point), and the neighbors' handles facing them.
    fn shown_handles(&self, node: NodeKey) -> Vec<(VertexRef, Side)> {
        let Some(contours) = self.contours_of(node) else {
            return Vec::new();
        };
        let mut refs: Vec<VertexRef> = if self.edit_path == Some(node) {
            self.editor.selection().vertices.clone()
        } else {
            Vec::new()
        };
        if let Some(pen) = self.pen.filter(|p| p.node == node) {
            if let Some(c) = contours.get(pen.contour) {
                refs.push(VertexRef::new(
                    pen.contour,
                    c.vertices.len().saturating_sub(1),
                ));
            }
        }
        let mut out = Vec::new();
        for r in refs {
            let Some(c) = contours.get(r.contour) else {
                continue;
            };
            let n = c.vertices.len();
            if r.index >= n {
                continue;
            }
            out.push((r, Side::In));
            out.push((r, Side::Out));
            if r.index > 0 || (c.closed && n > 1) {
                out.push((VertexRef::new(r.contour, (r.index + n - 1) % n), Side::Out));
            }
            if r.index + 1 < n || (c.closed && n > 1) {
                out.push((VertexRef::new(r.contour, (r.index + 1) % n), Side::In));
            }
        }
        out.retain(|&(r, side)| contours[r.contour].vertices[r.index].handle(side).is_some());
        out.sort_by_key(|&(r, side)| (r, side == Side::Out));
        out.dedup();
        out
    }

    fn handle_at(&self, node: NodeKey, pos: [f32; 2]) -> Option<(VertexRef, Side)> {
        let m = self.screen_matrix(node)?;
        let contours = self.contours_of(node)?;
        self.shown_handles(node).into_iter().find(|&(r, side)| {
            contours[r.contour].vertices[r.index]
                .handle_point(side)
                .is_some_and(|h| dist(apply_point(&m, h), pos) <= POINT_SLOP)
        })
    }

    // ---- Pen ----

    /// After undo or redo with the pen: continue from the selected point
    /// when it ends an open contour (the selection undo restores is the one
    /// from before the undone point).
    pub(super) fn resume_pen(&mut self) {
        if self.tool != super::Tool::Pen {
            return;
        }
        self.pen = None;
        let selection = self.editor.selection();
        let ([node], [r]) = (&selection.nodes[..], &selection.vertices[..]) else {
            return;
        };
        let state = PenState {
            node: *node,
            contour: r.contour,
        };
        if self
            .pen_contour(state)
            .is_some_and(|c| c.vertices.len() == r.index + 1)
        {
            self.pen = Some(state);
        }
        self.needs_render = true;
    }

    /// What a pen press at `pos` (screen) does; `None` outside every
    /// artboard.
    fn pen_classify(&self, pos: [f32; 2]) -> Option<PenAction> {
        if let Some(pen) = self.pen {
            if let (Some(c), Some(m)) = (self.pen_contour(pen), self.screen_matrix(pen.node)) {
                if c.vertices.len() >= 2
                    && dist(apply_point(&m, c.vertices[0].pos()), pos) <= POINT_SLOP
                {
                    return Some(PenAction::Close {
                        node: pen.node,
                        contour: pen.contour,
                    });
                }
                return Some(PenAction::Append {
                    node: pen.node,
                    contour: pen.contour,
                });
            }
        }
        if let Some(node) = self.selected_path() {
            let m = self.screen_matrix(node)?;
            let contours = self.contours_of(node)?;
            for (ci, c) in contours.iter().enumerate().filter(|(_, c)| !c.closed) {
                let last = c.vertices.len().saturating_sub(1);
                for index in [last, 0] {
                    if c.vertices
                        .get(index)
                        .is_some_and(|v| dist(apply_point(&m, v.pos()), pos) <= POINT_SLOP)
                    {
                        return Some(PenAction::Continue {
                            node,
                            contour: ci,
                            reverse: index == 0 && last > 0,
                        });
                    }
                }
            }
            if let Some(vertex) = self.vertex_at(node, pos) {
                return Some(PenAction::Remove { node, vertex });
            }
            if let Some(inverse) = m.invert() {
                let local = apply_point(&inverse, pos);
                if let Some((contour, segment, t, d)) = path::nearest_segment(contours, local) {
                    if d * scale_of(&m) <= HIT_SLOP {
                        return Some(PenAction::Insert {
                            node,
                            contour,
                            segment,
                            t,
                        });
                    }
                }
            }
            return Some(PenAction::NewContour { node });
        }
        let artboard = self.artboard_at(self.camera.to_canvas(pos))?;
        Some(PenAction::NewPath { artboard })
    }

    pub(super) fn pen_cursor(&self, pos: [f32; 2]) -> CursorHint {
        match self.pen_classify(pos) {
            Some(PenAction::Close { .. }) => CursorHint::PenClose,
            Some(PenAction::Insert { .. }) => CursorHint::PenAdd,
            Some(PenAction::Remove { .. }) => CursorHint::PenRemove,
            Some(_) => CursorHint::Pen,
            None => CursorHint::Default,
        }
    }

    pub(super) fn pen_press(&mut self, p: Pointer) -> Option<Drag> {
        let pos = p.pos();
        let Some(action) = self.pen_classify(pos) else {
            self.say("Draw inside an artboard");
            return None;
        };
        let raw = self.camera.to_canvas(pos);
        let own = match action {
            PenAction::Append { node, .. } | PenAction::NewContour { node } => Some(node),
            _ => None,
        };
        let artboard = match action {
            PenAction::NewPath { artboard } => Some(artboard),
            _ => own
                .and_then(|n| self.editor.doc().node(n))
                .map(|n| n.artboard),
        };
        let snap = (!p.ctrl && !p.shift).then(|| {
            let mut s = self.snapper(&[], own.map(|n| (n, &[][..])));
            if let Some(a) = artboard.and_then(|a| self.editor.doc().artboard(a)) {
                s.set_origin(a.data.position);
            }
            s
        });
        let mut marks = Vec::new();
        let start = match action {
            PenAction::Append { node, contour } if p.shift => {
                // 45° steps from the previous point.
                let last = self
                    .contours_of(node)
                    .and_then(|c| c.get(contour))
                    .and_then(|c| c.vertices.last())
                    .map(|v| v.pos());
                match (last, self.node_matrix(node)) {
                    (Some(v), Some(m)) => {
                        let prev = apply_point(&m, v);
                        let d = constrain([raw[0] - prev[0], raw[1] - prev[1]]);
                        [prev[0] + d[0], prev[1] + d[1]]
                    }
                    _ => raw,
                }
            }
            PenAction::Append { .. } | PenAction::NewContour { .. } | PenAction::NewPath { .. } => {
                snap.as_ref().map_or(raw, |s| s.snap_point(raw, &mut marks))
            }
            PenAction::Close { node, contour } => self
                .contours_of(node)
                .zip(self.node_matrix(node))
                .map_or(raw, |(c, m)| apply_point(&m, c[contour].vertices[0].pos())),
            _ => raw,
        };
        self.snap_marks = marks;
        self.needs_render = true;
        Some(Drag::Pen(PenDrag {
            action,
            start,
            current: start,
            press: pos,
            dragged: false,
            alt: p.alt,
            snap,
        }))
    }

    pub(super) fn pen_drag(
        &mut self,
        mut d: PenDrag,
        p: Pointer,
        marks: &mut Vec<SnapMark>,
    ) -> PenDrag {
        d.dragged |= dist(d.press, p.pos()) >= DRAG_THRESHOLD;
        let raw = self.camera.to_canvas(p.pos());
        d.current = if p.shift {
            let h = constrain([raw[0] - d.start[0], raw[1] - d.start[1]]);
            [d.start[0] + h[0], d.start[1] + h[1]]
        } else {
            match (&d.snap, p.ctrl) {
                (Some(s), false) => s.snap_point(raw, marks),
                _ => raw,
            }
        };
        d.alt = p.alt;
        d
    }

    /// The new point's handle (canvas), when the press was dragged.
    fn pen_handle(d: &PenDrag) -> Option<[f32; 2]> {
        let h = [d.current[0] - d.start[0], d.current[1] - d.start[1]];
        (d.dragged && h[0].hypot(h[1]) > 1e-4).then_some(h)
    }

    /// A new vertex at canvas `at` with canvas handle `h`, in a space whose
    /// matrix from canvas is `to_local`.
    fn new_vertex(to_local: &Mat2D, at: [f32; 2], h: Option<[f32; 2]>, alt: bool) -> Vertex {
        let p = apply_point(to_local, at);
        let mut v = Vertex::at(p[0], p[1]);
        if let Some(h) = h {
            let h = apply_point(&linear_part(to_local), h);
            v.out_handle = Some(h);
            if alt {
                v.mode = HandleMode::Detached;
            } else {
                v.in_handle = Some([-h[0], -h[1]]);
                v.mode = HandleMode::Mirrored;
            }
        }
        v
    }

    pub(super) fn pen_finish(&mut self, d: PenDrag) {
        let handle = Self::pen_handle(&d);
        let to_local = |ws: &Self, node: NodeKey| ws.node_matrix(node).and_then(|m| m.invert());
        match d.action {
            PenAction::Append { node, contour } => {
                let Some(inv) = to_local(self, node) else {
                    return;
                };
                let v = Self::new_vertex(&inv, d.start, handle, d.alt);
                let result = self.editor.apply("Add point", |tx| {
                    let mut contours = tx.contours(node)?;
                    let c = &mut contours[contour];
                    c.vertices.push(v);
                    let r = VertexRef::new(contour, c.vertices.len() - 1);
                    tx.set_contours(node, contours)?;
                    tx.selection = Selection::vertices(node, vec![r]);
                    Ok(())
                });
                if self.report(result).is_some() {
                    self.pen = Some(PenState { node, contour });
                }
            }
            PenAction::NewContour { node } => {
                let Some(inv) = to_local(self, node) else {
                    return;
                };
                let v = Self::new_vertex(&inv, d.start, handle, d.alt);
                let result = self.editor.apply("Add point", |tx| {
                    let mut contours = tx.contours(node)?;
                    contours.push(Contour {
                        closed: false,
                        vertices: vec![v],
                    });
                    let index = contours.len() - 1;
                    tx.set_contours(node, contours)?;
                    tx.selection = Selection::vertices(node, vec![VertexRef::new(index, 0)]);
                    Ok(index)
                });
                if let Some(contour) = self.report(result) {
                    self.pen = Some(PenState { node, contour });
                }
            }
            PenAction::NewPath { artboard } => {
                let Some(position) = self
                    .editor
                    .doc()
                    .artboard(artboard)
                    .map(|a| a.data.position)
                else {
                    return;
                };
                let inv = Mat2D::translate(-d.start[0], -d.start[1]);
                let v = Self::new_vertex(&inv, d.start, handle, d.alt);
                let mut data = NodeData::new(
                    "",
                    Geometry::Path {
                        contours: vec![Contour {
                            closed: false,
                            vertices: vec![v],
                        }],
                        fill_rule: FillRule::Nonzero,
                    },
                );
                data.transform.x = d.start[0] - position[0];
                data.transform.y = d.start[1] - position[1];
                data.strokes = vec![Paint {
                    kind: PaintKind::Solid(Rgba8::BLACK),
                    stroke: Some(StrokeStyle {
                        width: 1.0,
                        cap: Default::default(),
                        join: Default::default(),
                        miter_limit: 4.0,
                    }),
                }];
                let result = self.editor.apply("Add point", |tx| {
                    let index = tx.doc().artboard(artboard).map_or(0, |a| a.children.len());
                    let key = tx.add_node(artboard, None, index, data)?;
                    tx.selection = Selection::vertices(key, vec![VertexRef::new(0, 0)]);
                    Ok(key)
                });
                if let Some(node) = self.report(result) {
                    self.pen = Some(PenState { node, contour: 0 });
                }
            }
            PenAction::Close { node, contour } => {
                let Some(inv) = to_local(self, node) else {
                    return;
                };
                let h = handle.map(|h| apply_point(&linear_part(&inv), h));
                let result = self.editor.apply("Close path", |tx| {
                    let mut contours = tx.contours(node)?;
                    let c = &mut contours[contour];
                    c.closed = true;
                    if let Some(h) = h {
                        let first = &mut c.vertices[0];
                        first.mode = HandleMode::Mirrored;
                        first.out_handle = Some(h);
                        first.in_handle = Some([-h[0], -h[1]]);
                    }
                    tx.set_contours(node, contours)?;
                    tx.selection = Selection::vertices(node, vec![VertexRef::new(contour, 0)]);
                    Ok(())
                });
                self.report(result);
                self.pen = None;
            }
            PenAction::Continue {
                node,
                contour,
                reverse,
            } => {
                if reverse {
                    let result = self.editor.apply("Continue path", |tx| {
                        let mut contours = tx.contours(node)?;
                        path::reverse(&mut contours[contour]);
                        tx.set_contours(node, contours)
                    });
                    if self.report(result).is_none() {
                        return;
                    }
                }
                self.pen = Some(PenState { node, contour });
            }
            PenAction::Insert {
                node,
                contour,
                segment,
                t,
            } => {
                let result = self.editor.apply("Add point", |tx| {
                    let mut contours = tx.contours(node)?;
                    let i = path::split_segment(&mut contours[contour], segment, t);
                    tx.set_contours(node, contours)?;
                    tx.selection = Selection::vertices(node, vec![VertexRef::new(contour, i)]);
                    Ok(())
                });
                self.report(result);
            }
            PenAction::Remove { node, vertex } => {
                let result = self
                    .editor
                    .apply("Remove point", |tx| tx.delete_vertices(node, &[vertex]));
                self.report(result);
            }
        }
        self.needs_render = true;
    }

    // ---- Path edit mode ----

    pub(super) fn edit_press(&mut self, node: NodeKey, p: Pointer) -> Option<Drag> {
        let pos = p.pos();
        let data = self.editor.doc().node(node)?.data.clone();
        let m = self.node_matrix(node)?;
        let inv = m.invert()?;
        if let Some((vertex, side)) = self.handle_at(node, pos) {
            return Some(Drag::Pending {
                start: pos,
                then: Box::new(Drag::Handle(HandleDrag {
                    node,
                    vertex,
                    side,
                    data,
                    to_local: inv,
                    snap: None,
                })),
                click: None,
            });
        }
        if let Some(v) = self.vertex_at(node, pos) {
            let mut selection = self.editor.selection().clone();
            let selected = selection.vertices.contains(&v);
            let mut click = None;
            if p.shift {
                if selected {
                    click = Some(Click::DeselectVertex(v));
                } else {
                    selection.vertices.push(v);
                }
            } else if !selected {
                selection.vertices = vec![v];
            }
            self.editor.select(selection);
            let refs = self.editor.selection().vertices.clone();
            let Geometry::Path { contours, .. } = &data.geometry else {
                return None;
            };
            let anchor = apply_point(&m, contours[v.contour].vertices[v.index].pos());
            return Some(Drag::Pending {
                start: pos,
                then: Box::new(Drag::Points(PointsDrag {
                    node,
                    refs,
                    data,
                    start: pos,
                    anchor,
                    to_local: linear_part(&inv),
                    snap: None,
                })),
                click,
            });
        }
        let leaf = self.hit_leaf(pos);
        if leaf.is_some() && leaf != Some(node) {
            // Another layer: leave path editing and select as usual.
            self.edit_path = None;
            self.mark_view_changed();
            return None;
        }
        let base = if p.shift {
            self.editor.selection().vertices.clone()
        } else {
            self.editor.select(Selection::vertices(node, Vec::new()));
            Vec::new()
        };
        Some(Drag::Pending {
            start: pos,
            then: Box::new(Drag::VertexMarquee {
                start: pos,
                current: pos,
                base,
            }),
            click: None,
        })
    }

    pub(super) fn points_drag(
        &mut self,
        d: PointsDrag,
        p: Pointer,
        marks: &mut Vec<SnapMark>,
    ) -> PointsDrag {
        let pos = p.pos();
        let mut delta = [
            (pos[0] - d.start[0]) / self.camera.zoom,
            (pos[1] - d.start[1]) / self.camera.zoom,
        ];
        let mut lock = None;
        if p.shift {
            let axis = if delta[0].abs() > delta[1].abs() {
                1
            } else {
                0
            };
            delta[axis] = 0.0;
            lock = Some(axis);
        }
        if let (Some(snap), false) = (&d.snap, p.ctrl) {
            let target = [d.anchor[0] + delta[0], d.anchor[1] + delta[1]];
            let q = snap.snap_point(target, marks);
            for axis in 0..2 {
                if lock != Some(axis) {
                    delta[axis] = q[axis] - d.anchor[axis];
                }
            }
        }
        let local = apply_point(&d.to_local, delta);
        let mut data = d.data.clone();
        if let Geometry::Path { contours, .. } = &mut data.geometry {
            for r in &d.refs {
                if let Some(v) = contours
                    .get_mut(r.contour)
                    .and_then(|c| c.vertices.get_mut(r.index))
                {
                    v.x += local[0];
                    v.y += local[1];
                }
            }
        }
        let result = self.editor.update(|tx| tx.set_node(d.node, data));
        self.report(result);
        d
    }

    pub(super) fn handle_point_drag(
        &mut self,
        d: HandleDrag,
        p: Pointer,
        marks: &mut Vec<SnapMark>,
    ) -> HandleDrag {
        let raw = self.camera.to_canvas(p.pos());
        let mut data = d.data.clone();
        let Geometry::Path { contours, .. } = &mut data.geometry else {
            return d;
        };
        let Some(v) = contours
            .get_mut(d.vertex.contour)
            .and_then(|c| c.vertices.get_mut(d.vertex.index))
        else {
            return d;
        };
        let local = if p.shift {
            let m = d.to_local.invert().unwrap_or(Mat2D::IDENTITY);
            let at = apply_point(&m, v.pos());
            let h = constrain([raw[0] - at[0], raw[1] - at[1]]);
            apply_point(&d.to_local, [at[0] + h[0], at[1] + h[1]])
        } else {
            let q = match (&d.snap, p.ctrl) {
                (Some(s), false) => s.snap_point(raw, marks),
                _ => raw,
            };
            apply_point(&d.to_local, q)
        };
        if p.alt {
            v.mode = HandleMode::Detached;
        }
        let h = [local[0] - v.x, local[1] - v.y];
        path::set_handle(v, d.side, Some(h));
        let result = self.editor.update(|tx| tx.set_node(d.node, data));
        self.report(result);
        d
    }

    pub(super) fn vertex_marquee(&mut self, start: [f32; 2], pos: [f32; 2], base: &[VertexRef]) {
        let Some(node) = self.edit_path else { return };
        let rect = rect_of(start, pos);
        let camera = self.camera;
        let mut refs = base.to_vec();
        for (r, p) in self.vertex_points(node) {
            if rect.contains(camera.to_screen(p)) && !refs.contains(&r) {
                refs.push(r);
            }
        }
        self.editor.select(Selection::vertices(node, refs));
        self.needs_render = true;
    }

    /// Double-click on a vertex: corner ↔ mirrored.
    pub(super) fn toggle_smooth(&mut self, node: NodeKey, v: VertexRef) {
        let Some(contours) = self.contours_of(node) else {
            return;
        };
        let current = contours[v.contour].vertices[v.index];
        let mode = if current.in_handle.is_none() && current.out_handle.is_none() {
            HandleMode::Mirrored
        } else {
            HandleMode::Corner
        };
        let result = self.apply("Change point", |tx| {
            tx.set_vertex_mode(node, &[v], mode)?;
            tx.selection = Selection::vertices(node, vec![v]);
            Ok(())
        });
        self.report(result);
    }

    pub(super) fn nudge_vertices(&mut self, node: NodeKey, refs: &[VertexRef], d: [f32; 2]) {
        let Some(inv) = self.node_matrix(node).and_then(|m| m.invert()) else {
            return;
        };
        let local = apply_point(&linear_part(&inv), d);
        let result = self.apply("Nudge points", |tx| {
            let mut contours = tx.contours(node)?;
            for r in refs {
                if let Some(v) = contours
                    .get_mut(r.contour)
                    .and_then(|c| c.vertices.get_mut(r.index))
                {
                    v.x += local[0];
                    v.y += local[1];
                }
            }
            tx.set_contours(node, contours)
        });
        self.report(result);
    }

    // ---- Overlay ----

    pub(super) fn path_overlay(&self, items: &mut Vec<OverlayItem>) {
        let node = self.edit_path.or(if self.tool == super::Tool::Pen {
            self.pen.map(|p| p.node).or_else(|| self.selected_path())
        } else {
            None
        });
        if let Some(node) = node {
            self.vertices_overlay(node, items);
        }
        if self.tool == super::Tool::Pen {
            self.pen_preview(items);
        }
    }

    fn vertices_overlay(&self, node: NodeKey, items: &mut Vec<OverlayItem>) {
        let (Some(m), Some(contours)) = (self.screen_matrix(node), self.contours_of(node)) else {
            return;
        };
        let selected = &self.editor.selection().vertices;
        for (r, side) in self.shown_handles(node) {
            let v = contours[r.contour].vertices[r.index];
            let (Some(h), at) = (v.handle_point(side), apply_point(&m, v.pos())) else {
                continue;
            };
            let h = apply_point(&m, h);
            items.push(stroke(segment(at, h), ACCENT, 1.0));
            items.push(OverlayItem {
                path: marker(h, HANDLE_DOT, true),
                fill: Some(WHITE),
                stroke: Some((ACCENT, 1.0)),
            });
        }
        for (ci, c) in contours.iter().enumerate() {
            for (i, v) in c.vertices.iter().enumerate() {
                let at = apply_point(&m, v.pos());
                let on = selected.contains(&VertexRef::new(ci, i)) && self.edit_path == Some(node);
                items.push(OverlayItem {
                    path: marker([at[0].round(), at[1].round()], VERTEX_SIZE, false),
                    fill: Some(if on { ACCENT } else { WHITE }),
                    stroke: Some((ACCENT, 1.0)),
                });
            }
        }
    }

    /// The segment the pen would add, and the handles of a point being
    /// dragged out.
    fn pen_preview(&self, items: &mut Vec<OverlayItem>) {
        let to_screen = |p: [f32; 2]| self.camera.to_screen(p);
        // The open contour's last point and its out handle, on screen.
        let last = self.pen.and_then(|pen| {
            let c = self.pen_contour(pen)?;
            let m = self.screen_matrix(pen.node)?;
            let v = c.vertices.last()?;
            Some((
                apply_point(&m, v.pos()),
                v.handle_point(Side::Out).map(|h| apply_point(&m, h)),
            ))
        });
        let curve = |from: ([f32; 2], Option<[f32; 2]>), c2: [f32; 2], to: [f32; 2]| {
            let mut path = PathData::default();
            path.move_to(from.0);
            path.cubic_to(from.1.unwrap_or(from.0), c2, to);
            stroke(path, ACCENT, 1.0)
        };
        match &self.drag {
            Some(Drag::Pen(d)) => {
                let at = to_screen(d.start);
                let h =
                    Self::pen_handle(d).map(|h| [h[0] * self.camera.zoom, h[1] * self.camera.zoom]);
                let in_point = h
                    .filter(|_| !d.alt)
                    .map_or(at, |h| [at[0] - h[0], at[1] - h[1]]);
                match d.action {
                    PenAction::Append { .. } | PenAction::Close { .. } => {
                        if let Some(from) = last {
                            items.push(curve(from, in_point, at));
                        }
                    }
                    _ => {}
                }
                if let Some(h) = h {
                    let out = [at[0] + h[0], at[1] + h[1]];
                    items.push(stroke(segment(in_point, out), ACCENT, 1.0));
                    for p in [in_point, out] {
                        if p != at {
                            items.push(OverlayItem {
                                path: marker(p, HANDLE_DOT, true),
                                fill: Some(WHITE),
                                stroke: Some((ACCENT, 1.0)),
                            });
                        }
                    }
                }
            }
            None => {
                if let (Some(from), Some(pointer)) = (last, self.pointer) {
                    if !self.in_rulers(pointer) {
                        items.push(curve(from, pointer, pointer));
                    }
                }
            }
            _ => {}
        }
    }
}
