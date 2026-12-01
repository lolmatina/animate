//! The canvas side of the editor: camera, hit testing, the select and hand
//! tools, and the overlay they draw (`docs/design/phase-2-editor.md` §3, §5.1).
//!
//! Screen coordinates are CSS pixels from the canvas's top-left corner.
//! Canvas coordinates are the infinite canvas, where each artboard sits at
//! its position. The renderer multiplies screen coordinates by the device
//! pixel ratio.

use std::collections::HashSet;

use animate_core::{Mat2D, NodeId, Shape};
use animate_geometry::{PathData, Rect, build_path};

use crate::{
    ChangeSet, EditError, Editor, Selection,
    geom::{
        corners, fill_contains, flatten, mapped_bounds, outline_distance, scale_of, shape_bounds,
    },
    model::*,
};

/// Zoom limits (CSS pixels per canvas unit).
pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 256.0;
/// Pointer travel (CSS px) before a press becomes a drag.
const DRAG_THRESHOLD: f32 = 3.0;
/// How close (CSS px) the pointer must come to an outline.
const HIT_SLOP: f32 = 4.0;
/// Handle square size, and how far outside a corner rotation starts (CSS px).
const HANDLE_SIZE: f32 = 8.0;
const ROTATE_ZONE: f32 = 20.0;
/// Margin around everything when zooming to fit (CSS px).
const FIT_MARGIN: f32 = 48.0;

/// Overlay colors.
pub const ACCENT: Rgba8 = Rgba8([0x38, 0x8B, 0xFD, 0xFF]);
const ACCENT_FILL: Rgba8 = Rgba8([0x38, 0x8B, 0xFD, 0x24]);
const FRAME: Rgba8 = Rgba8([0x5C, 0x5F, 0x6A, 0xFF]);
const WHITE: Rgba8 = Rgba8([0xFF, 0xFF, 0xFF, 0xFF]);

/// Maps canvas coordinates to screen: `screen = (p - [x, y]) * zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn matrix(&self) -> Mat2D {
        Mat2D::scale(self.zoom, self.zoom) * Mat2D::translate(-self.x, -self.y)
    }

    pub fn to_canvas(&self, p: [f32; 2]) -> [f32; 2] {
        [p[0] / self.zoom + self.x, p[1] / self.zoom + self.y]
    }

    /// Zooms by `factor`, keeping the canvas point under `at` (screen) fixed.
    pub fn zoom_at(&mut self, factor: f32, at: [f32; 2]) {
        let anchor = self.to_canvas(at);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.x = anchor[0] - at[0] / self.zoom;
        self.y = anchor[1] - at[1] / self.zoom;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Hand,
}

/// A pointer event in screen coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub shift: bool,
    pub alt: bool,
    /// Ctrl (Cmd on macOS): selects the deepest node under the pointer.
    pub ctrl: bool,
    /// Middle button: pans with any tool.
    pub middle: bool,
}

impl Pointer {
    pub fn at(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            ..Self::default()
        }
    }

    fn pos(&self) -> [f32; 2] {
        [self.x, self.y]
    }
}

/// One thing the overlay draws, in screen coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayItem {
    pub path: PathData,
    pub fill: Option<Rgba8>,
    /// Color and width in CSS px.
    pub stroke: Option<(Rgba8, f32)>,
}

/// What the pointer is over, for the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorHint {
    Default,
    Move,
    /// A resize handle at this angle in degrees (0: horizontal).
    Resize(i32),
    Rotate,
    Grab,
    Grabbing,
}

/// A node's data and placement when a drag started.
#[derive(Clone, Debug)]
struct Grab {
    node: NodeKey,
    data: NodeData,
    /// The parent's inverse linear map (canvas → parent space).
    parent_inverse: Mat2D,
}

#[derive(Clone, Debug)]
enum Drag {
    /// Pressed, not yet moved past the threshold. `toggle`: a shift-press on
    /// a selected node deselects it if the press ends without a drag.
    Pending {
        start: [f32; 2],
        then: Box<Drag>,
        toggle: Option<NodeKey>,
    },
    Move {
        start: [f32; 2],
        grabs: Vec<Grab>,
    },
    Resize {
        grab: Grab,
        /// Corners clockwise from top-left (0, 2, 4, 6), edge midpoints
        /// between them.
        handle: usize,
        /// The node's box in geometry space.
        bounds: Rect,
        /// Screen → geometry space, at the start.
        to_local: Mat2D,
    },
    Rotate {
        grab: Grab,
        /// The box center in screen and geometry space.
        center: [f32; 2],
        local_center: [f32; 2],
        start_angle: f32,
    },
    Marquee {
        start: [f32; 2],
        current: [f32; 2],
        base: Vec<NodeKey>,
    },
    Pan {
        last: [f32; 2],
    },
}

impl Drag {
    fn is_gesture(&self) -> bool {
        matches!(
            self,
            Self::Move { .. } | Self::Resize { .. } | Self::Rotate { .. }
        )
    }
}

/// The editor plus everything about the canvas view.
pub struct Workspace {
    pub editor: Editor,
    pub camera: Camera,
    /// Canvas size in CSS px.
    viewport: [f32; 2],
    pub tool: Tool,
    /// Space bar held: pan.
    pub space: bool,
    drag: Option<Drag>,
    /// A gesture started by a panel (`begin_gesture`), not by a drag.
    panel_gesture: bool,
    hover: Option<NodeKey>,
    /// Zoom to fit once the viewport size is known.
    pending_fit: bool,
    needs_render: bool,
    /// Changes collected from the editor, plus the view flag, for the host.
    changes: ChangeSet,
    view_changed: bool,
    status: Option<String>,
}

impl Workspace {
    pub fn new(editor: Editor) -> Self {
        let view = editor.doc().meta.view;
        Self {
            camera: view.map_or_else(Camera::default, |v| Camera {
                x: v.x,
                y: v.y,
                zoom: v.zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            }),
            pending_fit: view.is_none(),
            editor,
            viewport: [0.0, 0.0],
            tool: Tool::Select,
            space: false,
            drag: None,
            panel_gesture: false,
            hover: None,
            needs_render: true,
            changes: ChangeSet::default(),
            view_changed: true,
            status: None,
        }
    }

    pub fn viewport(&self) -> [f32; 2] {
        self.viewport
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) {
        self.viewport = [width, height];
        if self.pending_fit && width > 0.0 && height > 0.0 {
            self.pending_fit = false;
            self.zoom_to_fit();
        }
        self.needs_render = true;
    }

    /// True when the canvas must be drawn again.
    pub fn needs_render(&mut self) -> bool {
        self.collect();
        self.needs_render
    }

    pub fn rendered(&mut self) {
        self.needs_render = false;
    }

    /// Everything that changed since the last call, and whether the view
    /// (camera, hover, tool) changed.
    pub fn take_changes(&mut self) -> (ChangeSet, bool) {
        self.collect();
        let view = std::mem::take(&mut self.view_changed);
        (std::mem::take(&mut self.changes), view)
    }

    /// The last refused edit's message, once.
    pub fn take_status(&mut self) -> Option<String> {
        self.status.take()
    }

    pub fn hover(&self) -> Option<NodeKey> {
        self.hover
    }

    /// Takes the editor's changes (keeping the active artboard in step with
    /// the selection) for the host.
    pub(crate) fn collect(&mut self) {
        let changes = self.editor.take_changes();
        if changes.is_empty() {
            return;
        }
        if changes.selection {
            let selection = self.editor.selection();
            let active = selection
                .nodes
                .first()
                .and_then(|&n| self.editor.doc().node(n))
                .map(|n| n.artboard)
                .or(selection.artboard);
            if active.is_some() {
                self.editor.meta_mut().active_artboard = active;
            }
        }
        if self
            .hover
            .is_some_and(|h| !self.editor.doc().is_live_node(h))
        {
            self.hover = None;
        }
        self.needs_render = true;
        self.changes.merge(changes);
    }

    /// The view changed in a way the workspace cannot see (tool, Space key):
    /// redraw and tell the host.
    pub fn mark_view_changed(&mut self) {
        self.needs_render = true;
        self.view_changed = true;
    }

    fn view_moved(&mut self) {
        self.needs_render = true;
        self.view_changed = true;
        self.editor.meta_mut().view = Some(View {
            x: self.camera.x,
            y: self.camera.y,
            zoom: self.camera.zoom,
        });
    }

    pub(crate) fn report<T>(&mut self, result: Result<T, EditError>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(err) => {
                self.status = Some(err.to_string());
                self.view_changed = true;
                None
            }
        }
    }

    // ---- Camera ----

    pub fn wheel(&mut self, dx: f32, dy: f32, zoom: bool, at: [f32; 2]) {
        if zoom {
            self.camera.zoom_at((-dy * 0.01).exp(), at);
        } else {
            self.camera.x += dx / self.camera.zoom;
            self.camera.y += dy / self.camera.zoom;
        }
        self.view_moved();
    }

    /// Zooms by `factor` around the viewport center.
    pub fn zoom_by(&mut self, factor: f32) {
        let center = [self.viewport[0] / 2.0, self.viewport[1] / 2.0];
        self.camera.zoom_at(factor, center);
        self.view_moved();
    }

    /// Sets the zoom, around the viewport center.
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom_by(zoom / self.camera.zoom);
    }

    /// Fits the selection, or else every artboard, in the viewport.
    pub fn zoom_to_fit(&mut self) {
        let bounds = self.selection_bounds().or_else(|| {
            self.editor
                .doc()
                .artboards()
                .map(|(_, a)| artboard_rect(a))
                .reduce(|a, b| a.union(&b))
        });
        let Some(b) = bounds else { return };
        let [vw, vh] = self.viewport;
        let (w, h) = (b.width().max(1.0), b.height().max(1.0));
        let zoom = ((vw - 2.0 * FIT_MARGIN) / w)
            .min((vh - 2.0 * FIT_MARGIN) / h)
            .clamp(MIN_ZOOM, 4.0);
        self.camera.zoom = zoom;
        self.camera.x = (b.min[0] + b.max[0]) / 2.0 - vw / (2.0 * zoom);
        self.camera.y = (b.min[1] + b.max[1]) / 2.0 - vh / (2.0 * zoom);
        self.view_moved();
    }

    // ---- Pointer ----

    pub fn pointer_down(&mut self, p: Pointer) {
        // A second button while dragging finishes the first drag.
        self.end_gestures();
        let pos = p.pos();
        if p.middle || self.space || self.tool == Tool::Hand {
            self.drag = Some(Drag::Pan { last: pos });
            self.view_changed = true;
            return;
        }
        if let Some(drag) = self.handle_drag(pos) {
            self.drag = Some(Drag::Pending {
                start: pos,
                then: Box::new(drag),
                toggle: None,
            });
            return;
        }
        if let Some(target) = self.hit_target(pos, p.ctrl) {
            let mut nodes = self.editor.selection().nodes.clone();
            let selected = nodes.contains(&target);
            if p.shift && !selected {
                nodes.push(target);
            } else if !selected {
                nodes = vec![target];
            }
            self.editor.select(Selection::nodes(nodes));
            let grabs = self.grabs(&self.editor.selection().nodes.clone());
            self.drag = Some(Drag::Pending {
                start: pos,
                then: Box::new(Drag::Move { start: pos, grabs }),
                toggle: (p.shift && selected).then_some(target),
            });
            return;
        }
        let base = if p.shift {
            self.editor.selection().nodes.clone()
        } else {
            self.editor.select(Selection::default());
            Vec::new()
        };
        self.drag = Some(Drag::Pending {
            start: pos,
            then: Box::new(Drag::Marquee {
                start: pos,
                current: pos,
                base,
            }),
            toggle: None,
        });
    }

    pub fn pointer_move(&mut self, p: Pointer) {
        let pos = p.pos();
        match self.drag.take() {
            None => {
                let hover = if self.tool == Tool::Select && !self.space {
                    self.hit_target(pos, p.ctrl)
                } else {
                    None
                };
                if hover != self.hover {
                    self.hover = hover;
                    self.needs_render = true;
                }
            }
            Some(Drag::Pending {
                start,
                then,
                toggle,
            }) => {
                if dist(start, pos) < DRAG_THRESHOLD {
                    self.drag = Some(Drag::Pending {
                        start,
                        then,
                        toggle,
                    });
                    return;
                }
                let drag = *then;
                if drag.is_gesture() {
                    let label = match drag {
                        Drag::Move { .. } => "Move",
                        Drag::Resize { .. } => "Resize",
                        _ => "Rotate",
                    };
                    self.editor.begin(label);
                }
                self.hover = None;
                self.drag = Some(drag);
                self.drag_to(p);
            }
            Some(drag) => {
                self.drag = Some(drag);
                self.drag_to(p);
            }
        }
    }

    pub fn pointer_up(&mut self, p: Pointer) {
        if self.drag.is_some() {
            self.pointer_move(p);
        }
        if let Some(drag) = self.drag.take() {
            self.finish(drag);
        }
    }

    /// Escape: cancels a drag, or else selects the parent (or nothing).
    pub fn escape(&mut self) {
        if let Some(drag) = self.drag.take() {
            if drag.is_gesture() {
                self.editor.cancel();
            }
            self.needs_render = true;
            return;
        }
        let selection = self.editor.selection();
        let parent = selection
            .nodes
            .first()
            .and_then(|&n| self.editor.doc().node(n))
            .and_then(|n| n.parent);
        self.editor
            .select(Selection::nodes(parent.into_iter().collect()));
    }

    pub fn is_dragging(&self) -> bool {
        matches!(&self.drag, Some(d) if !matches!(d, Drag::Pending { .. }))
    }

    pub fn cursor(&self, pos: [f32; 2]) -> CursorHint {
        match &self.drag {
            Some(Drag::Pan { .. }) => return CursorHint::Grabbing,
            Some(Drag::Move { .. }) => return CursorHint::Move,
            Some(Drag::Rotate { .. }) => return CursorHint::Rotate,
            Some(Drag::Resize { handle, .. }) => return self.resize_cursor(*handle),
            _ => {}
        }
        if self.space || self.tool == Tool::Hand {
            return CursorHint::Grab;
        }
        match self.handle_drag(pos) {
            Some(Drag::Resize { handle, .. }) => self.resize_cursor(handle),
            Some(Drag::Rotate { .. }) => CursorHint::Rotate,
            _ => CursorHint::Default,
        }
    }

    fn resize_cursor(&self, handle: usize) -> CursorHint {
        let rotation = self
            .single_box()
            .map_or(0.0, |(_, _, m)| m.b.atan2(m.a).to_degrees());
        // Base angles are counterclockwise (y up); the screen rotation is
        // clockwise (y down), so it subtracts.
        let base = [135, 90, 45, 0, 135, 90, 45, 0][handle % 8];
        CursorHint::Resize((base - rotation.round() as i32).rem_euclid(180))
    }

    fn drag_to(&mut self, p: Pointer) {
        let pos = p.pos();
        let Some(drag) = self.drag.take() else { return };
        let drag = match drag {
            Drag::Pan { last } => {
                self.camera.x -= (pos[0] - last[0]) / self.camera.zoom;
                self.camera.y -= (pos[1] - last[1]) / self.camera.zoom;
                self.view_moved();
                Drag::Pan { last: pos }
            }
            Drag::Move { start, grabs } => {
                let mut d = [
                    (pos[0] - start[0]) / self.camera.zoom,
                    (pos[1] - start[1]) / self.camera.zoom,
                ];
                if p.shift {
                    // Lock to the main axis.
                    if d[0].abs() > d[1].abs() {
                        d[1] = 0.0;
                    } else {
                        d[0] = 0.0;
                    }
                }
                let result = self.editor.update(|tx| {
                    for g in &grabs {
                        tx.set_node(g.node, moved(g, d))?;
                    }
                    Ok(())
                });
                self.report(result);
                Drag::Move { start, grabs }
            }
            Drag::Resize {
                grab,
                handle,
                bounds,
                to_local,
            } => {
                let (x, y) = to_local.transform_point(pos[0], pos[1]);
                let data = resized(&grab.data, &bounds, handle, [x, y], p.shift);
                let result = self.editor.update(|tx| tx.set_node(grab.node, data));
                self.report(result);
                Drag::Resize {
                    grab,
                    handle,
                    bounds,
                    to_local,
                }
            }
            Drag::Rotate {
                grab,
                center,
                local_center,
                start_angle,
            } => {
                let angle = (pos[1] - center[1]).atan2(pos[0] - center[0]);
                let mut delta = (angle - start_angle).to_degrees();
                if p.shift {
                    delta = (delta / 15.0).round() * 15.0;
                }
                let data = rotated(&grab.data, local_center, delta);
                let result = self.editor.update(|tx| tx.set_node(grab.node, data));
                self.report(result);
                Drag::Rotate {
                    grab,
                    center,
                    local_center,
                    start_angle,
                }
            }
            Drag::Marquee { start, base, .. } => {
                let rect = rect_of(start, pos);
                let mut nodes = base.clone();
                for target in self.marquee_targets(&rect) {
                    if !nodes.contains(&target) {
                        nodes.push(target);
                    }
                }
                self.editor.select(Selection::nodes(nodes));
                self.needs_render = true;
                Drag::Marquee {
                    start,
                    current: pos,
                    base,
                }
            }
            pending @ Drag::Pending { .. } => pending,
        };
        self.drag = Some(drag);
    }

    fn finish(&mut self, drag: Drag) {
        if drag.is_gesture() {
            self.editor.commit();
        }
        if let Drag::Pending {
            toggle: Some(node), ..
        } = drag
        {
            let mut nodes = self.editor.selection().nodes.clone();
            nodes.retain(|&n| n != node);
            self.editor.select(Selection::nodes(nodes));
        }
        self.needs_render = true;
        self.view_changed = true;
    }

    // ---- Keyboard commands ----

    pub fn undo(&mut self) {
        self.cancel_gestures();
        self.editor.undo();
    }

    pub fn redo(&mut self) {
        self.cancel_gestures();
        self.editor.redo();
    }

    /// Cancels a drag or a panel gesture in progress.
    fn cancel_gestures(&mut self) {
        if let Some(drag) = self.drag.take() {
            if drag.is_gesture() {
                self.editor.cancel();
            }
            self.needs_render = true;
        }
        if std::mem::take(&mut self.panel_gesture) {
            self.editor.cancel();
        }
    }

    /// Commits a drag or a panel gesture in progress, so another edit can
    /// start.
    pub(crate) fn end_gestures(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.finish(drag);
        }
        if std::mem::take(&mut self.panel_gesture) {
            self.editor.commit();
        }
    }

    /// Starts a gesture driven by a panel (scrubbing a number field). Ends
    /// any other gesture first.
    pub fn begin_gesture(&mut self, label: &str) {
        self.end_gestures();
        self.editor.begin(label);
        self.panel_gesture = true;
    }

    /// Replaces the panel gesture's edit (see [`Editor::update`]). Without a
    /// panel gesture, nothing happens.
    pub fn update_gesture<R>(
        &mut self,
        edit: impl FnOnce(&mut crate::Tx) -> Result<R, EditError>,
    ) -> Result<Option<R>, EditError> {
        if !self.panel_gesture {
            return Ok(None);
        }
        self.editor.update(edit).map(Some)
    }

    pub fn commit_gesture(&mut self) {
        if std::mem::take(&mut self.panel_gesture) {
            self.editor.commit();
        }
    }

    pub fn cancel_gesture(&mut self) {
        if std::mem::take(&mut self.panel_gesture) {
            self.editor.cancel();
        }
    }

    /// Runs one edit as one undo step, after ending any gesture.
    pub fn apply<R>(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut crate::Tx) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        self.end_gestures();
        self.editor.apply(label, edit)
    }

    /// Deletes the selected nodes, or the selected artboard.
    pub fn delete_selection(&mut self) {
        self.cancel_gestures();
        let selection = self.editor.selection().clone();
        let result = if !selection.nodes.is_empty() {
            self.editor
                .apply("Delete", |tx| tx.delete_nodes(&selection.nodes))
        } else if let Some(artboard) = selection.artboard {
            self.editor
                .apply("Delete artboard", |tx| tx.delete_artboard(artboard))
        } else {
            return;
        };
        self.report(result);
    }

    /// Moves the selection by `d` canvas units, as one undo step.
    pub fn nudge(&mut self, d: [f32; 2]) {
        if self.drag.is_some() {
            return;
        }
        let grabs = self.grabs(&self.editor.selection().nodes.clone());
        if grabs.is_empty() {
            return;
        }
        let result = self.apply("Nudge", |tx| {
            for g in &grabs {
                tx.set_node(g.node, moved(g, d))?;
            }
            Ok(())
        });
        self.report(result);
    }

    /// Selects the siblings of the selection, or every top-level node.
    pub fn select_all(&mut self) {
        let doc = self.editor.doc();
        let nodes: Vec<NodeKey> = match self.editor.selection().nodes.first() {
            Some(&n) => {
                let node = doc.node(n).expect("live");
                doc.siblings(node.artboard, node.parent).to_vec()
            }
            None => doc
                .artboards()
                .flat_map(|(_, a)| a.children.iter().copied())
                .collect(),
        };
        let nodes = nodes.into_iter().filter(|&n| !self.locked(n)).collect();
        self.editor.select(Selection::nodes(nodes));
    }

    // ---- Geometry queries ----

    /// A node's matrix to canvas coordinates (as projected).
    pub fn node_matrix(&self, key: NodeKey) -> Option<Mat2D> {
        let node = self.editor.doc().node(key)?;
        let artboard = self.editor.doc().artboard(node.artboard)?;
        let p = self.editor.projection(node.artboard)?;
        let id = p.node_id(key)?;
        let [x, y] = artboard.data.position;
        Some(Mat2D::translate(x, y) * p.instance().world_transform(id))
    }

    /// A node's box in its own geometry space: its shape's bounds, or for a
    /// group the bounds of its descendants.
    pub fn node_box(&self, key: NodeKey) -> Option<Rect> {
        let node = self.editor.doc().node(key)?;
        let p = self.editor.projection(node.artboard)?;
        let id = p.node_id(key)?;
        let template = p.template();
        let shape = &template.nodes.shape[id.index()];
        if *shape != Shape::Group {
            return shape_bounds(shape);
        }
        let inverse = p.instance().world_transform(id).invert()?;
        let end = template.nodes.subtree_end[id.index()] as usize;
        (id.index() + 1..end)
            .filter(|&j| !template.nodes.clip[j])
            .filter_map(|j| {
                let local = shape_bounds(&template.nodes.shape[j])?;
                let m = inverse * p.instance().world_transform(NodeId(j as u32));
                Some(mapped_bounds(&local, &m))
            })
            .reduce(|a, b| a.union(&b))
    }

    /// A node's bounding box in canvas coordinates.
    pub fn node_canvas_bounds(&self, key: NodeKey) -> Option<Rect> {
        Some(mapped_bounds(&self.node_box(key)?, &self.node_matrix(key)?))
    }

    /// The selected nodes' bounding box in canvas coordinates.
    pub fn selection_bounds(&self) -> Option<Rect> {
        self.editor
            .selection()
            .nodes
            .iter()
            .filter_map(|&n| self.node_canvas_bounds(n))
            .reduce(|a, b| a.union(&b))
    }

    /// Artboards' screen rectangles (for labels drawn by the host).
    pub fn artboard_screen_rects(&self) -> Vec<(ArtboardKey, Rect)> {
        let camera = self.camera.matrix();
        self.editor
            .doc()
            .artboards()
            .map(|(k, a)| (k, mapped_bounds(&artboard_rect(a), &camera)))
            .collect()
    }

    fn locked(&self, key: NodeKey) -> bool {
        let doc = self.editor.doc();
        std::iter::successors(Some(key), |&k| doc.node(k).and_then(|n| n.parent))
            .any(|k| doc.node(k).is_some_and(|n| n.data.locked))
    }

    /// The topmost unlocked shape under a screen point.
    pub fn hit_leaf(&self, screen: [f32; 2]) -> Option<NodeKey> {
        let p = self.camera.to_canvas(screen);
        let slop = HIT_SLOP / self.camera.zoom;
        let doc = self.editor.doc();
        let artboards: Vec<_> = doc.artboards().collect();
        for (key, artboard) in artboards.into_iter().rev() {
            if !artboard_rect(artboard).contains(p) {
                continue;
            }
            let projection = self.editor.projection(key)?;
            let template = projection.template();
            let instance = projection.instance();
            let [ax, ay] = artboard.data.position;
            let local = [p[0] - ax, p[1] - ay];
            for i in (0..template.nodes.len()).rev() {
                let id = NodeId(i as u32);
                let shape = &template.nodes.shape[i];
                if template.nodes.clip[i] || *shape == Shape::Group {
                    continue;
                }
                let node = projection.node_key(id)?;
                if self.locked(node) {
                    continue;
                }
                let world = instance.world_transform(id);
                let range = template.nodes.paints[i];
                let half_stroke = instance.paints()[range.strokes()]
                    .iter()
                    .filter_map(|p| p.stroke)
                    .map(|s| s.width / 2.0)
                    .fold(0.0, f32::max);
                if hits_shape(shape, &world, range.fills > 0, half_stroke, slop, local)
                    && inside_clips(template, instance, i, local)
                {
                    return Some(node);
                }
            }
            return None;
        }
        None
    }

    /// The node a click at `screen` selects: the leaf with `deep`, else the
    /// ancestor at the level of the current selection (when the leaf is
    /// inside the selection's parent), else the top-level ancestor.
    pub fn hit_target(&self, screen: [f32; 2], deep: bool) -> Option<NodeKey> {
        let leaf = self.hit_leaf(screen)?;
        if deep {
            return Some(leaf);
        }
        let doc = self.editor.doc();
        let chain: Vec<NodeKey> =
            std::iter::successors(Some(leaf), |&k| doc.node(k).and_then(|n| n.parent)).collect();
        let context = self
            .editor
            .selection()
            .nodes
            .first()
            .and_then(|&n| doc.node(n))
            .and_then(|n| n.parent);
        if let Some(context) = context {
            if let Some(&k) = chain
                .iter()
                .find(|&&k| doc.node(k).is_some_and(|n| n.parent == Some(context)))
            {
                return Some(k);
            }
        }
        chain.last().copied()
    }

    /// Top-level nodes whose screen bounds meet `rect`.
    fn marquee_targets(&self, rect: &Rect) -> Vec<NodeKey> {
        let camera = self.camera.matrix();
        let doc = self.editor.doc();
        doc.artboards()
            .flat_map(|(_, a)| a.children.iter().copied())
            .filter(|&n| !self.locked(n) && !doc.node(n).is_some_and(|n| n.data.hidden))
            .filter(|&n| {
                self.node_canvas_bounds(n)
                    .is_some_and(|b| !mapped_bounds(&b, &camera).intersect(rect).is_empty())
            })
            .collect()
    }

    /// The single selected node's box, screen matrix and canvas matrix, when
    /// it can be resized and rotated.
    fn single_box(&self) -> Option<(NodeKey, Rect, Mat2D)> {
        let selection = self.editor.selection();
        let [node] = selection.nodes[..] else {
            return None;
        };
        if self.locked(node) {
            return None;
        }
        let rect = self.node_box(node)?;
        let m = self.camera.matrix() * self.node_matrix(node)?;
        (scale_of(&m) > 1e-6).then_some((node, rect, m))
    }

    /// A resize or rotate drag for a handle under `pos`, if any.
    fn handle_drag(&self, pos: [f32; 2]) -> Option<Drag> {
        if self.tool != Tool::Select || self.space {
            return None;
        }
        let (node, rect, m) = self.single_box()?;
        let points = handle_points(&rect);
        let screen: Vec<[f32; 2]> = points
            .iter()
            .map(|&[x, y]| {
                let (x, y) = m.transform_point(x, y);
                [x, y]
            })
            .collect();
        let grab = self.grabs(&[node]).pop()?;
        let to_local = m.invert()?;
        for (handle, &h) in screen.iter().enumerate() {
            if dist(h, pos) <= HANDLE_SIZE / 2.0 + 2.0 {
                return Some(Drag::Resize {
                    grab,
                    handle,
                    bounds: rect,
                    to_local,
                });
            }
        }
        let (lx, ly) = to_local.transform_point(pos[0], pos[1]);
        let outside = !rect.contains([lx, ly]);
        let near_corner = screen
            .iter()
            .step_by(2)
            .any(|&c| dist(c, pos) <= ROTATE_ZONE);
        if outside && near_corner {
            let local_center = [
                (rect.min[0] + rect.max[0]) / 2.0,
                (rect.min[1] + rect.max[1]) / 2.0,
            ];
            let (cx, cy) = m.transform_point(local_center[0], local_center[1]);
            return Some(Drag::Rotate {
                grab,
                center: [cx, cy],
                local_center,
                start_angle: (pos[1] - cy).atan2(pos[0] - cx),
            });
        }
        None
    }

    /// Start data for moving `nodes`: unlocked ones, without those inside
    /// another moved node.
    fn grabs(&self, nodes: &[NodeKey]) -> Vec<Grab> {
        let doc = self.editor.doc();
        let set: HashSet<NodeKey> = nodes.iter().copied().collect();
        nodes
            .iter()
            .copied()
            .filter(|&n| !self.locked(n))
            .filter(|&n| {
                !std::iter::successors(doc.node(n).and_then(|x| x.parent), |&k| {
                    doc.node(k).and_then(|x| x.parent)
                })
                .any(|a| set.contains(&a))
            })
            .filter_map(|n| {
                let node = doc.node(n)?;
                let parent = match node.parent {
                    Some(p) => self.node_matrix(p)?,
                    None => {
                        let [x, y] = doc.artboard(node.artboard)?.data.position;
                        Mat2D::translate(x, y)
                    }
                };
                let linear = Mat2D {
                    e: 0.0,
                    f: 0.0,
                    ..parent
                };
                Some(Grab {
                    node: n,
                    data: node.data.clone(),
                    parent_inverse: linear.invert()?,
                })
            })
            .collect()
    }

    // ---- Overlay ----

    /// What to draw over the artwork, in screen coordinates.
    pub fn overlay(&self) -> Vec<OverlayItem> {
        let mut items = Vec::new();
        let camera = self.camera.matrix();
        let selection = self.editor.selection();
        let doc = self.editor.doc();

        for (key, artboard) in doc.artboards() {
            let rect = mapped_bounds(&artboard_rect(artboard), &camera);
            let selected = selection.artboard == Some(key);
            items.push(stroke(
                PathData::rect(snap_rect(rect)),
                if selected { ACCENT } else { FRAME },
                if selected { 2.0 } else { 1.0 },
            ));
        }

        if let Some(hover) = self.hover.filter(|h| !selection.nodes.contains(h)) {
            if let Some(path) = self.outline(hover) {
                items.push(stroke(path, ACCENT, 1.5));
            }
        }
        for &node in &selection.nodes {
            if let Some(path) = self.outline(node) {
                items.push(stroke(path, ACCENT, 1.0));
            }
        }

        if let Some((_, rect, m)) = self.single_box() {
            items.push(stroke(polygon(&corners(&rect, &m)), ACCENT, 1.0));
            if !self.is_dragging() {
                for [x, y] in handle_points(&rect) {
                    let (x, y) = m.transform_point(x, y);
                    let half = HANDLE_SIZE / 2.0;
                    let square = snap_rect(Rect::new(x - half, y - half, x + half, y + half));
                    items.push(OverlayItem {
                        path: PathData::rect(square),
                        fill: Some(WHITE),
                        stroke: Some((ACCENT, 1.0)),
                    });
                }
            }
        } else if selection.nodes.len() > 1 {
            if let Some(b) = self.selection_bounds() {
                let rect = mapped_bounds(&b, &camera);
                items.push(stroke(PathData::rect(snap_rect(rect)), ACCENT, 1.0));
            }
        }

        if let Some(Drag::Marquee { start, current, .. }) = &self.drag {
            items.push(OverlayItem {
                path: PathData::rect(snap_rect(rect_of(*start, *current))),
                fill: Some(ACCENT_FILL),
                stroke: Some((ACCENT, 1.0)),
            });
        }
        items
    }

    /// A node's outline on screen: its path, or a group's box.
    fn outline(&self, key: NodeKey) -> Option<PathData> {
        let m = self.camera.matrix() * self.node_matrix(key)?;
        let node = self.editor.doc().node(key)?;
        let p = self.editor.projection(node.artboard)?;
        let id = p.node_id(key)?;
        match &p.template().nodes.shape[id.index()] {
            Shape::Group => Some(polygon(&corners(&self.node_box(key)?, &m))),
            shape => {
                let path = build_path(shape)?;
                Some(crate::geom::map_path(&path, &m))
            }
        }
    }
}

fn artboard_rect(a: &Artboard) -> Rect {
    let [x, y] = a.data.position;
    Rect::new(x, y, x + a.data.width, y + a.data.height)
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn rect_of(a: [f32; 2], b: [f32; 2]) -> Rect {
    Rect::new(
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    )
}

/// Rounds to half pixels so 1 px lines are crisp at DPR 1.
fn snap_rect(r: Rect) -> Rect {
    let s = |v: f32| v.round() + 0.5;
    Rect::new(s(r.min[0]), s(r.min[1]), s(r.max[0]), s(r.max[1]))
}

fn stroke(path: PathData, color: Rgba8, width: f32) -> OverlayItem {
    OverlayItem {
        path,
        fill: None,
        stroke: Some((color, width)),
    }
}

fn polygon(points: &[[f32; 2]]) -> PathData {
    let mut path = PathData::default();
    for (i, &p) in points.iter().enumerate() {
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    path
}

/// Handle positions on a box: corners clockwise from top-left with edge
/// midpoints between them.
fn handle_points(r: &Rect) -> [[f32; 2]; 8] {
    let (x0, y0, x1, y1) = (r.min[0], r.min[1], r.max[0], r.max[1]);
    let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    [
        [x0, y0],
        [xm, y0],
        [x1, y0],
        [x1, ym],
        [x1, y1],
        [xm, y1],
        [x0, y1],
        [x0, ym],
    ]
}

/// Whether `p` (artboard space) hits a shape drawn with `world`.
fn hits_shape(
    shape: &Shape,
    world: &Mat2D,
    filled: bool,
    half_stroke: f32,
    slop: f32,
    p: [f32; 2],
) -> bool {
    let Some(bounds) = shape_bounds(shape) else {
        return false;
    };
    let Some(inverse) = world.invert() else {
        return false;
    };
    let scale = scale_of(world).max(1e-6);
    let reach = half_stroke + slop / scale;
    let (x, y) = inverse.transform_point(p[0], p[1]);
    if !bounds.outset(reach).contains([x, y]) {
        return false;
    }
    let Some(path) = build_path(shape) else {
        return false;
    };
    let lines = flatten(&path, (slop / scale / 4.0).max(1e-4));
    (filled && fill_contains(&lines, path.fill_rule, [x, y]))
        || outline_distance(&lines, [x, y]) <= reach
}

/// Whether `p` (artboard space) is inside every clip that applies to node
/// `i`: clip siblings before it and before each of its ancestors.
fn inside_clips(
    template: &animate_core::Artboard,
    instance: &animate_core::Instance,
    i: usize,
    p: [f32; 2],
) -> bool {
    let nodes = &template.nodes;
    let mut current = Some(i);
    while let Some(c) = current {
        let parent = nodes.parent[c];
        let start = parent.map_or(0, |p| p.index() + 1);
        for j in start..c {
            if nodes.clip[j] && nodes.parent[j] == parent {
                let world = instance.world_transform(NodeId(j as u32));
                let Some(path) = build_path(&nodes.shape[j]) else {
                    return false;
                };
                let Some(inverse) = world.invert() else {
                    return false;
                };
                let (x, y) = inverse.transform_point(p[0], p[1]);
                let lines = flatten(&path, 0.05 / scale_of(&world).max(1e-6));
                if !fill_contains(&lines, path.fill_rule, [x, y]) {
                    return false;
                }
            }
        }
        current = parent.map(NodeId::index);
    }
    true
}

/// `g` moved by `d` canvas units.
fn moved(g: &Grab, d: [f32; 2]) -> NodeData {
    let (dx, dy) = g.parent_inverse.transform_point(d[0], d[1]);
    let mut data = g.data.clone();
    data.transform.x += dx;
    data.transform.y += dy;
    data
}

/// The node's linear map `R(rotation) · S(scale)`.
fn linear(t: &Transform) -> Mat2D {
    Mat2D::compose(
        0.0,
        0.0,
        t.rotation.to_radians(),
        t.scale_x,
        t.scale_y,
        0.0,
        0.0,
    )
}

/// `data` resized by dragging `handle` of its geometry box `b` to `q`
/// (geometry space), keeping the opposite handle fixed.
fn resized(data: &NodeData, b: &Rect, handle: usize, q: [f32; 2], keep_aspect: bool) -> NodeData {
    let points = handle_points(b);
    let h = points[handle % 8];
    let a = points[(handle + 4) % 8];
    let moves_x = handle % 4 != 1;
    let moves_y = handle % 4 != 3;
    let factor = |axis: usize, moves: bool| {
        let span = h[axis] - a[axis];
        if moves && span != 0.0 {
            (q[axis] - a[axis]) / span
        } else {
            1.0
        }
    };
    let (mut sx, mut sy) = (factor(0, moves_x), factor(1, moves_y));
    if keep_aspect && moves_x && moves_y {
        let s = sx.abs().max(sy.abs());
        sx = s.copysign(sx);
        sy = s.copysign(sy);
    }
    // Avoid collapsing to a singular transform.
    let floor = |s: f32| {
        if s.abs() < 1e-3 {
            1e-3f32.copysign(s)
        } else {
            s
        }
    };
    let (sx, sy) = (floor(sx), floor(sy));
    // Scaling around the anchor `a`, in geometry space.
    let scale_about = |p: [f32; 2]| [a[0] + (p[0] - a[0]) * sx, a[1] + (p[1] - a[1]) * sy];

    let mut out = data.clone();
    let t = data.transform;
    match &mut out.geometry {
        Geometry::Rect { w, h: height, .. } | Geometry::Ellipse { w, h: height } => {
            *w = (*w * sx).abs();
            *height = (*height * sy).abs();
            // The geometry stays centered on the local origin: move the node
            // so the new center lands where scaling about `a` puts it.
            let center = scale_about([(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0]);
            let (dx, dy) = linear(&t).transform_point(center[0], center[1]);
            out.transform.x += dx;
            out.transform.y += dy;
        }
        Geometry::Path { contours, .. } => {
            for v in contours.iter_mut().flat_map(|c| c.vertices.iter_mut()) {
                [v.x, v.y] = scale_about([v.x, v.y]);
                for handle in [&mut v.in_handle, &mut v.out_handle].into_iter().flatten() {
                    *handle = [handle[0] * sx, handle[1] * sy];
                }
            }
        }
        Geometry::Group => {
            out.transform.scale_x = t.scale_x * sx;
            out.transform.scale_y = t.scale_y * sy;
            // Keep the anchor where it was: T + L(a - o) = T' + L'(a - o).
            let ao = [a[0] - t.origin_x, a[1] - t.origin_y];
            let (x0, y0) = linear(&t).transform_point(ao[0], ao[1]);
            let (x1, y1) = linear(&out.transform).transform_point(ao[0], ao[1]);
            out.transform.x += x0 - x1;
            out.transform.y += y0 - y1;
        }
    }
    out
}

/// `data` rotated by `delta` degrees around `center` (geometry space).
fn rotated(data: &NodeData, center: [f32; 2], delta: f32) -> NodeData {
    let mut out = data.clone();
    let t = data.transform;
    out.transform.rotation = t.rotation + delta;
    let co = [center[0] - t.origin_x, center[1] - t.origin_y];
    let (x0, y0) = linear(&t).transform_point(co[0], co[1]);
    let (x1, y1) = linear(&out.transform).transform_point(co[0], co[1]);
    out.transform.x += x0 - x1;
    out.transform.y += y0 - y1;
    out
}
