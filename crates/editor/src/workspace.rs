//! The canvas side of the editor: camera, hit testing, tools (select, hand,
//! rectangle, ellipse, pen, path edit, guides), snapping, and the overlay
//! and rulers they draw (`docs/design/phase-2-editor.md` §3, §5.1, and the
//! milestone 5 plan).
//!
//! Screen coordinates are CSS pixels from the canvas's top-left corner.
//! Canvas coordinates are the infinite canvas, where each artboard sits at
//! its position. The renderer multiplies screen coordinates by the device
//! pixel ratio.

pub mod animate;
mod draw;
pub mod graph;
mod guides;
mod import;
mod pen;
pub mod rulers;
pub mod timeline;

use std::collections::HashSet;

use animate_core::{Mat2D, NodeId, Shape};
use animate_geometry::{PathData, Rect, build_path};

use crate::{
    ChangeSet, Clipboard, EditError, Editor, Selection,
    geom::{
        corners, fill_contains, flatten, mapped_bounds, outline_distance, scale_of, shape_bounds,
    },
    model::*,
    snap::{GuideLine, SnapMark, SnapSettings, Snapper},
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
const SNAP: Rgba8 = Rgba8([0xF2, 0x48, 0x22, 0xFF]);
const GUIDE: Rgba8 = Rgba8([0xFF, 0x3D, 0x8B, 0xFF]);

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

    pub fn to_screen(&self, p: [f32; 2]) -> [f32; 2] {
        [(p[0] - self.x) * self.zoom, (p[1] - self.y) * self.zoom]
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
    Rect,
    Ellipse,
    Pen,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Hand => "hand",
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Pen => "pen",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Select,
            Self::Hand,
            Self::Rect,
            Self::Ellipse,
            Self::Pen,
        ]
        .into_iter()
        .find(|t| t.name() == name)
    }
}

/// A pointer event in screen coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub shift: bool,
    pub alt: bool,
    /// Ctrl (Cmd on macOS): selects the deepest node under the pointer on a
    /// press; turns snapping off while dragging.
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
    Crosshair,
    Pen,
    /// The pen closes the contour.
    PenClose,
    /// The pen adds a point on a segment.
    PenAdd,
    /// The pen removes a point.
    PenRemove,
}

impl CursorHint {
    pub fn name(self) -> String {
        match self {
            Self::Default => "default".into(),
            Self::Move => "move".into(),
            Self::Resize(angle) => format!("resize:{angle}"),
            Self::Rotate => "rotate".into(),
            Self::Grab => "grab".into(),
            Self::Grabbing => "grabbing".into(),
            Self::Crosshair => "crosshair".into(),
            Self::Pen => "pen".into(),
            Self::PenClose => "pen-close".into(),
            Self::PenAdd => "pen-add".into(),
            Self::PenRemove => "pen-remove".into(),
        }
    }
}

/// A node's data and placement when a drag started.
#[derive(Clone, Debug)]
struct Grab {
    node: NodeKey,
    /// As shown: base values, or values at the playhead in Animate mode.
    data: NodeData,
    /// The parent's inverse linear map (canvas → parent space).
    parent_inverse: Mat2D,
    /// Resize by scale, whatever the geometry (Animate mode: `w`, `h` and
    /// contours are not animatable).
    scale_only: bool,
}

/// A node of a multi-selection being resized or rotated.
#[derive(Clone, Debug)]
struct BoxItem {
    grab: Grab,
    /// Its box in geometry space and its matrix to canvas, at the start.
    local_box: Rect,
    matrix: Mat2D,
}

/// What a press does if it ends without a drag.
#[derive(Clone, Copy, Debug)]
enum Click {
    /// Shift-press on a selected node: deselect it.
    Deselect(NodeKey),
    /// Shift-press on a selected vertex: deselect it.
    DeselectVertex(VertexRef),
}

enum Drag {
    /// Pressed, not yet moved past the threshold.
    Pending {
        start: [f32; 2],
        then: Box<Drag>,
        click: Option<Click>,
    },
    Move {
        start: [f32; 2],
        grabs: Vec<Grab>,
        /// The selection's canvas box at the start.
        start_box: Option<Rect>,
        snap: Option<Box<Snapper>>,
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
        /// Geometry → canvas, at the start.
        matrix: Mat2D,
        snap: Option<Box<Snapper>>,
    },
    Rotate {
        grab: Grab,
        /// The box center in screen and geometry space.
        center: [f32; 2],
        local_center: [f32; 2],
        start_angle: f32,
    },
    /// Several nodes, scaled with the selection box (canvas space).
    BoxResize {
        items: Vec<BoxItem>,
        handle: usize,
        bounds: Rect,
        snap: Option<Box<Snapper>>,
    },
    BoxRotate {
        items: Vec<BoxItem>,
        /// The box center in screen and canvas space.
        center: [f32; 2],
        canvas_center: [f32; 2],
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
    Draw(draw::DrawDrag),
    Pen(pen::PenDrag),
    Points(pen::PointsDrag),
    Handle(pen::HandleDrag),
    VertexMarquee {
        start: [f32; 2],
        current: [f32; 2],
        base: Vec<VertexRef>,
    },
    Guide(guides::GuideDrag),
}

impl Drag {
    /// Drags that are one live transaction (`Editor::begin`).
    fn gesture_label(&self) -> Option<&'static str> {
        match self {
            Self::Move { .. } => Some("Move"),
            Self::Resize { .. } | Self::BoxResize { .. } => Some("Resize"),
            Self::Rotate { .. } | Self::BoxRotate { .. } => Some("Rotate"),
            Self::Points(_) => Some("Move points"),
            Self::Handle(_) => Some("Edit handle"),
            _ => None,
        }
    }

    fn is_gesture(&self) -> bool {
        self.gesture_label().is_some()
    }
}

/// The selection's frame: one node's box in its geometry space, or the
/// canvas box of several. `screen` maps the box to the screen.
struct Frame {
    rect: Rect,
    screen: Mat2D,
    single: Option<NodeKey>,
}

/// The editor plus everything about the canvas view.
pub struct Workspace {
    pub editor: Editor,
    pub camera: Camera,
    /// Canvas size in CSS px.
    viewport: [f32; 2],
    tool: Tool,
    /// Space bar held: pan.
    pub space: bool,
    pub snapping: SnapSettings,
    /// Rulers shown: presses on them drag out guides.
    rulers: bool,
    drag: Option<Drag>,
    /// A gesture started by a panel (`begin_gesture`), not by a drag.
    panel_gesture: bool,
    hover: Option<NodeKey>,
    /// The path whose vertices are being edited.
    edit_path: Option<NodeKey>,
    /// The pen's open contour.
    pen: Option<pen::PenState>,
    /// The pointer's last position (pen preview).
    pointer: Option<[f32; 2]>,
    /// What the current drag snapped to (canvas coordinates).
    snap_marks: Vec<SnapMark>,
    /// Zoom to fit once the viewport size is known.
    pending_fit: bool,
    needs_render: bool,
    /// Changes collected from the editor, plus the view flag, for the host.
    changes: ChangeSet,
    view_changed: bool,
    status: Option<String>,
    /// Design/Animate mode, the chosen animation, playhead and playback.
    pub(crate) anim: animate::AnimateState,
    /// The timeline's view and drag.
    pub(crate) timeline: timeline::TimelineState,
    /// The curve editor's value view, track pick and drag.
    pub(crate) curves: graph::CurvesState,
    /// Copied nodes (`copy_nodes`).
    clipboard: Clipboard,
    /// What `paste` pastes.
    pub(crate) last_copied: Copied,
}

/// What was copied last: keys (timeline) or nodes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Copied {
    #[default]
    Nothing,
    Keys,
    Nodes,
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
            snapping: SnapSettings::default(),
            rulers: false,
            drag: None,
            panel_gesture: false,
            hover: None,
            edit_path: None,
            pen: None,
            pointer: None,
            snap_marks: Vec::new(),
            needs_render: true,
            changes: ChangeSet::default(),
            view_changed: true,
            status: None,
            anim: animate::AnimateState::default(),
            timeline: timeline::TimelineState::default(),
            curves: graph::CurvesState::default(),
            clipboard: Clipboard::default(),
            last_copied: Copied::Nothing,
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

    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// Switches tools; ends a drag, the pen's contour and path editing.
    /// Drawing tools are refused in Animate mode.
    pub fn set_tool(&mut self, tool: Tool) {
        self.end_gestures();
        if self.anim.on && !matches!(tool, Tool::Select | Tool::Hand) {
            self.say("Switch to Design mode to draw.");
            return;
        }
        self.tool = tool;
        self.pen = None;
        self.edit_path = None;
        self.hover = None;
        self.mark_view_changed();
    }

    pub fn rulers(&self) -> bool {
        self.rulers
    }

    pub fn set_rulers(&mut self, shown: bool) {
        self.rulers = shown;
        self.mark_view_changed();
    }

    /// The path being edited (path edit mode), if any.
    pub fn editing_path(&self) -> Option<NodeKey> {
        self.edit_path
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
    /// (camera, hover, tool, path editing) changed.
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

    /// Takes the editor's changes (keeping the active artboard, path editing
    /// and the pen in step with the selection) for the host.
    pub(crate) fn collect(&mut self) {
        let changes = self.editor.take_changes();
        if changes.is_empty() {
            return;
        }
        let refresh_animate = changes.selection
            || changes.document
            || !changes.animations.is_empty()
            || changes.artboard_list;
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
            self.curves_selection_changed();
        }
        // An undo can detach the active artboard (one added or imported):
        // fall back to the first.
        let doc = self.editor.doc();
        let stale = doc
            .meta
            .active_artboard
            .is_some_and(|a| !doc.artboard(a).is_some_and(|a| a.attached));
        if stale {
            let first = doc.artboards().next().map(|(k, _)| k);
            self.editor.meta_mut().active_artboard = first;
        }
        if self
            .hover
            .is_some_and(|h| !self.editor.doc().is_live_node(h))
        {
            self.hover = None;
        }
        let single = match self.editor.selection().nodes[..] {
            [n] => Some(n),
            _ => None,
        };
        if self.edit_path.is_some() && (self.edit_path != single || !self.is_path(single)) {
            self.edit_path = None;
            self.view_changed = true;
        }
        if let Some(pen) = self.pen {
            if Some(pen.node) != single || self.pen_contour(pen).is_none() {
                self.pen = None;
            }
        }
        self.needs_render = true;
        self.timeline.dirty = true;
        if refresh_animate || !changes.nodes.is_empty() || !changes.structure.is_empty() {
            // Rows show layer names and follow the layer tree.
            self.changes.timeline = true;
        }
        self.changes.merge(changes);
        if refresh_animate {
            self.sync_animate();
        }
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

    fn say(&mut self, message: &str) {
        self.status = Some(message.to_owned());
        self.view_changed = true;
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
        if let Some(b) = bounds {
            self.fit_rect(b);
        }
    }

    /// Fits a canvas rectangle in the viewport (zoom at most 4).
    fn fit_rect(&mut self, b: Rect) {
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

    /// The visible part of the canvas.
    fn view_rect(&self) -> Rect {
        let a = self.camera.to_canvas([0.0, 0.0]);
        let b = self.camera.to_canvas(self.viewport);
        Rect::new(a[0], a[1], b[0], b[1])
    }

    // ---- Pointer ----

    pub fn pointer_down(&mut self, p: Pointer) {
        // A second button while dragging finishes the first drag.
        self.end_gestures();
        let pos = p.pos();
        self.pointer = Some(pos);
        if p.middle || self.space || self.tool == Tool::Hand {
            self.drag = Some(Drag::Pan { last: pos });
            self.view_changed = true;
            return;
        }
        if let Some(drag) = self.ruler_press(pos) {
            self.drag = Some(drag);
            return;
        }
        match self.tool {
            Tool::Rect | Tool::Ellipse => {
                self.drag = self.draw_press(p);
                return;
            }
            Tool::Pen => {
                self.drag = self.pen_press(p);
                return;
            }
            Tool::Select | Tool::Hand => {}
        }
        if let Some(node) = self.edit_path {
            if let Some(drag) = self.edit_press(node, p) {
                self.drag = Some(drag);
                return;
            }
        }
        if let Some(drag) = self.guide_press(pos) {
            self.drag = Some(drag);
            return;
        }
        if let Some(drag) = self.handle_drag(pos) {
            self.drag = Some(Drag::Pending {
                start: pos,
                then: Box::new(drag),
                click: None,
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
                then: Box::new(Drag::Move {
                    start: pos,
                    grabs,
                    start_box: None,
                    snap: None,
                }),
                click: (p.shift && selected).then_some(Click::Deselect(target)),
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
            click: None,
        });
    }

    pub fn pointer_move(&mut self, p: Pointer) {
        let pos = p.pos();
        self.pointer = Some(pos);
        match self.drag.take() {
            None => {
                let hover = if self.tool == Tool::Select && !self.space && self.edit_path.is_none()
                {
                    self.hit_target(pos, p.ctrl)
                } else {
                    None
                };
                if hover != self.hover {
                    self.hover = hover;
                    self.needs_render = true;
                }
                if self.pen.is_some() {
                    self.needs_render = true;
                }
            }
            Some(Drag::Pending { start, then, click }) => {
                if dist(start, pos) < DRAG_THRESHOLD {
                    self.drag = Some(Drag::Pending { start, then, click });
                    return;
                }
                let mut drag = *then;
                let mut started = false;
                if let (true, Drag::Move { grabs, .. }) = (p.alt, &mut drag) {
                    // Alt-drag: duplicate once, then move the copies; one
                    // undo step.
                    let nodes: Vec<NodeKey> = grabs.iter().map(|g| g.node).collect();
                    let copies = self
                        .editor
                        .begin_with("Duplicate", |tx| tx.duplicate_nodes(&nodes));
                    let Some(copies) = self.report(copies) else {
                        return;
                    };
                    *grabs = self.grabs(&copies);
                    started = true;
                }
                self.prepare(&mut drag);
                if let (false, Some(label)) = (started, drag.gesture_label()) {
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

    /// A double click: enters path editing on a path, toggles a vertex
    /// between corner and smooth while editing, leaves editing on empty
    /// space, or selects one level deeper in a group.
    pub fn double_click(&mut self, p: Pointer) {
        if self.tool != Tool::Select || self.space {
            return;
        }
        self.end_gestures();
        let pos = p.pos();
        if self.anim.on {
            // No path editing in Animate mode; a double click selects one
            // level deeper.
            if let Some(leaf) = self.hit_leaf(pos) {
                let doc = self.editor.doc();
                let chain: Vec<NodeKey> =
                    std::iter::successors(Some(leaf), |&k| doc.node(k).and_then(|n| n.parent))
                        .collect();
                if let [current] = self.editor.selection().nodes[..] {
                    if let Some(i) = chain.iter().position(|&k| k == current).filter(|&i| i > 0) {
                        self.editor.select(Selection::nodes(vec![chain[i - 1]]));
                    }
                }
            }
            return;
        }
        if let Some(node) = self.edit_path {
            if let Some(v) = self.vertex_at(node, pos) {
                self.toggle_smooth(node, v);
            } else if self.hit_leaf(pos) != Some(node) {
                self.edit_path = None;
                self.mark_view_changed();
            }
            return;
        }
        let Some(leaf) = self.hit_leaf(pos) else {
            return;
        };
        let selected = self.editor.selection().nodes.clone();
        let doc = self.editor.doc();
        let chain: Vec<NodeKey> =
            std::iter::successors(Some(leaf), |&k| doc.node(k).and_then(|n| n.parent)).collect();
        if let [current] = selected[..] {
            if current == leaf {
                if self.is_path(Some(leaf)) {
                    self.edit_path = Some(leaf);
                    self.mark_view_changed();
                }
                return;
            }
            // One level deeper than the selected group.
            if let Some(i) = chain.iter().position(|&k| k == current) {
                if i > 0 {
                    self.editor.select(Selection::nodes(vec![chain[i - 1]]));
                }
                return;
            }
        }
        let target = self.hit_target(pos, false).unwrap_or(leaf);
        self.editor.select(Selection::nodes(vec![target]));
        if target == leaf && self.is_path(Some(leaf)) {
            self.edit_path = Some(leaf);
            self.mark_view_changed();
        }
    }

    /// A right-click: returns whether the host shows the selection's context
    /// menu. With the Select tool it does: a node under the pointer that is
    /// not selected becomes the selection (a selected one keeps the
    /// selection, so several can be acted on); empty space clears it. In
    /// path editing the path stays selected. A drag in progress is cancelled.
    /// Other tools (and Space) show no menu.
    pub fn context_menu(&mut self, p: Pointer) -> bool {
        self.cancel_gestures();
        if self.tool != Tool::Select || self.space || self.in_rulers(p.pos()) {
            return false;
        }
        if self.edit_path.is_some() {
            return true;
        }
        match self.hit_target(p.pos(), p.ctrl) {
            Some(t) if self.editor.selection().nodes.contains(&t) => {}
            Some(t) => self.editor.select(Selection::nodes(vec![t])),
            None => self.editor.select(Selection::default()),
        }
        self.hover = None;
        self.needs_render = true;
        true
    }

    /// Enter: ends the pen's contour, leaves path editing, or starts editing
    /// the selected path.
    pub fn enter(&mut self) {
        self.end_gestures();
        if self.pen.take().is_some() {
            self.needs_render = true;
            return;
        }
        if self.edit_path.take().is_some() {
            self.mark_view_changed();
            return;
        }
        if let [node] = self.editor.selection().nodes[..] {
            if self.is_path(Some(node)) && !self.locked(node) {
                if self.anim.on {
                    self.say("Switch to Design mode to edit points.");
                    return;
                }
                self.edit_path = Some(node);
                self.mark_view_changed();
            }
        }
    }

    /// Escape: cancels a drag; else ends the pen's contour, leaves the pen,
    /// or leaves path editing; else selects the parent (or nothing).
    pub fn escape(&mut self) {
        if self.cancel_timeline_drag() || self.cancel_curves_drag() {
            return;
        }
        if let Some(drag) = self.drag.take() {
            if drag.is_gesture() {
                self.editor.cancel();
            }
            self.snap_marks.clear();
            self.needs_render = true;
            return;
        }
        if self.pen.take().is_some() {
            self.needs_render = true;
            return;
        }
        if self.tool == Tool::Pen {
            self.set_tool(Tool::Select);
            return;
        }
        if self.edit_path.take().is_some() {
            self.editor
                .select(Selection::nodes(self.editor.selection().nodes.clone()));
            self.mark_view_changed();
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
            Some(Drag::Move { .. } | Drag::Points(_)) => return CursorHint::Move,
            Some(Drag::Rotate { .. } | Drag::BoxRotate { .. }) => return CursorHint::Rotate,
            Some(Drag::Resize { handle, .. } | Drag::BoxResize { handle, .. }) => {
                return self.resize_cursor(*handle);
            }
            Some(Drag::Guide(g)) => return guides::cursor(g.axis),
            Some(Drag::Draw(_)) => return CursorHint::Crosshair,
            Some(Drag::Pen(_)) => return CursorHint::Pen,
            _ => {}
        }
        if self.space || self.tool == Tool::Hand {
            return CursorHint::Grab;
        }
        if self.in_rulers(pos) {
            return CursorHint::Default;
        }
        match self.tool {
            Tool::Rect | Tool::Ellipse => return CursorHint::Crosshair,
            Tool::Pen => return self.pen_cursor(pos),
            Tool::Select | Tool::Hand => {}
        }
        if self.edit_path.is_some() {
            return CursorHint::Default;
        }
        if let Some((_, _, axis)) = self.guide_at(pos) {
            return guides::cursor(axis);
        }
        match self.handle_drag(pos) {
            Some(Drag::Resize { handle, .. } | Drag::BoxResize { handle, .. }) => {
                self.resize_cursor(handle)
            }
            Some(Drag::Rotate { .. } | Drag::BoxRotate { .. }) => CursorHint::Rotate,
            _ => CursorHint::Default,
        }
    }

    fn resize_cursor(&self, handle: usize) -> CursorHint {
        let rotation = self
            .frame()
            .map_or(0.0, |f| f.screen.b.atan2(f.screen.a).to_degrees());
        // Base angles are counterclockwise (y up); the screen rotation is
        // clockwise (y down), so it subtracts.
        let base = [135, 90, 45, 0, 135, 90, 45, 0][handle % 8];
        CursorHint::Resize((base - rotation.round() as i32).rem_euclid(180))
    }

    /// Builds what a drag needs once it really starts (snapping targets).
    fn prepare(&self, drag: &mut Drag) {
        match drag {
            Drag::Move {
                grabs,
                start_box,
                snap,
                ..
            } => {
                let nodes: Vec<NodeKey> = grabs.iter().map(|g| g.node).collect();
                *start_box = nodes
                    .iter()
                    .filter_map(|&n| self.node_canvas_bounds(n))
                    .reduce(|a, b| a.union(&b));
                *snap = Some(self.snapper(&nodes, None));
            }
            Drag::Resize { grab, snap, .. } => *snap = Some(self.snapper(&[grab.node], None)),
            Drag::BoxResize { items, snap, .. } => {
                let nodes: Vec<NodeKey> = items.iter().map(|i| i.grab.node).collect();
                *snap = Some(self.snapper(&nodes, None));
            }
            Drag::Points(d) => d.snap = Some(self.snapper(&[d.node], Some((d.node, &d.refs)))),
            Drag::Handle(d) => {
                d.snap = Some(self.snapper(&[d.node], Some((d.node, &[d.vertex]))));
            }
            _ => {}
        }
    }

    /// Snap targets for a drag: everything visible except `exclude` (and
    /// their subtrees). `own`: a path whose vertices stay point targets,
    /// except the listed ones.
    fn snapper(&self, exclude: &[NodeKey], own: Option<(NodeKey, &[VertexRef])>) -> Box<Snapper> {
        let doc = self.editor.doc();
        let excluded: HashSet<NodeKey> = exclude.iter().copied().collect();
        let mut rects = Vec::new();
        let mut guide_lines = Vec::new();
        let mut points = Vec::new();
        for (artboard, a) in doc.artboards() {
            let r = artboard_rect(a);
            rects.push(r);
            for g in &a.data.guides {
                let axis = guide_axis(g.axis);
                guide_lines.push(GuideLine {
                    axis,
                    value: a.data.position[axis] + g.position,
                    span: [r.min[1 - axis], r.max[1 - axis]],
                });
            }
            for n in doc.preorder(artboard) {
                let skip = std::iter::successors(Some(n), |&k| doc.node(k).and_then(|x| x.parent))
                    .any(|k| excluded.contains(&k));
                let node = doc.node(n).expect("attached");
                if let Some((path, skipped)) = own.filter(|(p, _)| *p == n) {
                    points.extend(
                        self.vertex_points(path)
                            .into_iter()
                            .filter(|(r, _)| !skipped.contains(r))
                            .map(|(_, p)| p),
                    );
                }
                if skip || node.data.clip {
                    continue;
                }
                if let Some(b) = self.node_canvas_bounds(n) {
                    rects.push(b);
                }
                if matches!(node.data.geometry, Geometry::Path { .. }) {
                    points.extend(self.vertex_points(n).into_iter().map(|(_, p)| p));
                }
            }
        }
        let origin = self.pixel_origin(exclude.first().copied());
        Box::new(Snapper::new(
            rects,
            guide_lines,
            points,
            self.snapping,
            self.camera.zoom,
            self.view_rect(),
            origin,
        ))
    }

    /// The whole-unit grid's origin: the node's artboard, else the active
    /// one.
    fn pixel_origin(&self, node: Option<NodeKey>) -> [f32; 2] {
        let doc = self.editor.doc();
        node.and_then(|n| doc.node(n))
            .map(|n| n.artboard)
            .or(doc.meta.active_artboard)
            .and_then(|a| doc.artboard(a))
            .map_or([0.0, 0.0], |a| a.data.position)
    }

    /// A path's vertices in canvas coordinates.
    fn vertex_points(&self, node: NodeKey) -> Vec<(VertexRef, [f32; 2])> {
        let Some(m) = self.node_matrix(node) else {
            return Vec::new();
        };
        let Some(Geometry::Path { contours, .. }) =
            self.editor.doc().node(node).map(|n| &n.data.geometry)
        else {
            return Vec::new();
        };
        contours
            .iter()
            .enumerate()
            .flat_map(|(ci, c)| {
                c.vertices.iter().enumerate().map(move |(i, v)| {
                    let (x, y) = m.transform_point(v.x, v.y);
                    (VertexRef::new(ci, i), [x, y])
                })
            })
            .collect()
    }

    fn drag_to(&mut self, p: Pointer) {
        let pos = p.pos();
        let Some(drag) = self.drag.take() else { return };
        let mut marks = Vec::new();
        let drag = match drag {
            Drag::Pan { last } => {
                self.camera.x -= (pos[0] - last[0]) / self.camera.zoom;
                self.camera.y -= (pos[1] - last[1]) / self.camera.zoom;
                self.view_moved();
                Drag::Pan { last: pos }
            }
            Drag::Move {
                start,
                grabs,
                start_box,
                snap,
            } => {
                let mut d = [
                    (pos[0] - start[0]) / self.camera.zoom,
                    (pos[1] - start[1]) / self.camera.zoom,
                ];
                let mut lock = None;
                if p.shift {
                    // Lock to the main axis.
                    lock = Some(if d[0].abs() > d[1].abs() { 1 } else { 0 });
                    d[lock.expect("set")] = 0.0;
                }
                if let (Some(snap), Some(b), false) = (&snap, start_box, p.ctrl) {
                    let moved = Rect::new(
                        b.min[0] + d[0],
                        b.min[1] + d[1],
                        b.max[0] + d[0],
                        b.max[1] + d[1],
                    );
                    let offset = snap.snap_box(&moved, &mut marks);
                    for axis in 0..2 {
                        if lock != Some(axis) {
                            d[axis] += offset[axis];
                        }
                    }
                }
                let result = self.editor.update(|tx| {
                    for g in &grabs {
                        tx.set_node(g.node, moved(g, d))?;
                    }
                    Ok(())
                });
                self.report(result);
                Drag::Move {
                    start,
                    grabs,
                    start_box,
                    snap,
                }
            }
            Drag::Resize {
                grab,
                handle,
                bounds,
                to_local,
                matrix,
                snap,
            } => {
                let mut target = pos;
                if let (Some(snap), false) = (&snap, p.ctrl) {
                    target = self.snap_handle(snap, &matrix, handle, pos, &mut marks);
                }
                let (x, y) = to_local.transform_point(target[0], target[1]);
                let data = resized(&grab, &bounds, handle, [x, y], p.shift);
                let result = self.editor.update(|tx| tx.set_node(grab.node, data));
                self.report(result);
                Drag::Resize {
                    grab,
                    handle,
                    bounds,
                    to_local,
                    matrix,
                    snap,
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
            Drag::BoxResize {
                items,
                handle,
                bounds,
                snap,
            } => {
                let mut target = self.camera.to_canvas(pos);
                if let (Some(snap), false) = (&snap, p.ctrl) {
                    let screen = self.snap_handle(snap, &Mat2D::IDENTITY, handle, pos, &mut marks);
                    target = self.camera.to_canvas(screen);
                }
                let (sx, sy, anchor) = box_factors(&bounds, handle, target, p.shift);
                let result = self.editor.update(|tx| {
                    for item in &items {
                        tx.set_node(item.grab.node, box_scaled(item, anchor, sx, sy))?;
                    }
                    Ok(())
                });
                self.report(result);
                Drag::BoxResize {
                    items,
                    handle,
                    bounds,
                    snap,
                }
            }
            Drag::BoxRotate {
                items,
                center,
                canvas_center,
                start_angle,
            } => {
                let angle = (pos[1] - center[1]).atan2(pos[0] - center[0]);
                let mut delta = (angle - start_angle).to_degrees();
                if p.shift {
                    delta = (delta / 15.0).round() * 15.0;
                }
                let result = self.editor.update(|tx| {
                    for item in &items {
                        tx.set_node(item.grab.node, box_rotated(item, canvas_center, delta))?;
                    }
                    Ok(())
                });
                self.report(result);
                Drag::BoxRotate {
                    items,
                    center,
                    canvas_center,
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
            Drag::Draw(d) => Drag::Draw(self.draw_drag(d, p, &mut marks)),
            Drag::Pen(d) => Drag::Pen(self.pen_drag(d, p, &mut marks)),
            Drag::Points(d) => Drag::Points(self.points_drag(d, p, &mut marks)),
            Drag::Handle(d) => Drag::Handle(self.handle_point_drag(d, p, &mut marks)),
            Drag::VertexMarquee { start, base, .. } => {
                self.vertex_marquee(start, pos, &base);
                Drag::VertexMarquee {
                    start,
                    current: pos,
                    base,
                }
            }
            Drag::Guide(g) => Drag::Guide(self.guide_drag(g, p, &mut marks)),
            pending @ Drag::Pending { .. } => pending,
        };
        self.snap_marks = marks;
        self.needs_render = true;
        self.drag = Some(drag);
    }

    /// Snaps a dragged resize handle (screen `pos`) on the canvas axes it
    /// moves along. `matrix` maps the box to the canvas (identity for a
    /// selection box); boxes rotated in canvas space are not snapped.
    fn snap_handle(
        &self,
        snap: &Snapper,
        matrix: &Mat2D,
        handle: usize,
        pos: [f32; 2],
        marks: &mut Vec<SnapMark>,
    ) -> [f32; 2] {
        const E: f32 = 1e-4;
        let straight = matrix.b.abs() < E && matrix.c.abs() < E;
        let swapped = matrix.a.abs() < E && matrix.d.abs() < E;
        if !straight && !swapped {
            return pos;
        }
        let (mut mx, mut my) = (handle % 4 != 1, handle % 4 != 3);
        if swapped {
            std::mem::swap(&mut mx, &mut my);
        }
        let mut q = self.camera.to_canvas(pos);
        if mx {
            q[0] = snap.snap_value(0, q[0], [q[1], q[1]], marks);
        }
        if my {
            q[1] = snap.snap_value(1, q[1], [q[0], q[0]], marks);
        }
        self.camera.to_screen(q)
    }

    fn finish(&mut self, drag: Drag) {
        if drag.is_gesture() {
            self.editor.commit();
        }
        match drag {
            Drag::Pending {
                click: Some(Click::Deselect(node)),
                ..
            } => {
                let mut nodes = self.editor.selection().nodes.clone();
                nodes.retain(|&n| n != node);
                self.editor.select(Selection::nodes(nodes));
            }
            Drag::Pending {
                click: Some(Click::DeselectVertex(v)),
                ..
            } => {
                let mut selection = self.editor.selection().clone();
                selection.vertices.retain(|&r| r != v);
                self.editor.select(selection);
            }
            Drag::Draw(d) => self.draw_finish(d),
            Drag::Pen(d) => self.pen_finish(d),
            Drag::Guide(g) => self.guide_finish(g),
            _ => {}
        }
        self.snap_marks.clear();
        self.needs_render = true;
        self.view_changed = true;
    }

    // ---- Keyboard commands ----

    pub fn undo(&mut self) {
        self.cancel_gestures();
        self.editor.undo();
        self.resume_pen();
    }

    pub fn redo(&mut self) {
        self.cancel_gestures();
        self.editor.redo();
        self.resume_pen();
    }

    /// Cancels a drag or a panel gesture in progress, and pauses playback.
    fn cancel_gestures(&mut self) {
        self.pause();
        self.cancel_timeline_drag();
        self.cancel_curves_drag();
        if let Some(drag) = self.drag.take() {
            if drag.is_gesture() {
                self.editor.cancel();
            }
            self.snap_marks.clear();
            self.needs_render = true;
        }
        if std::mem::take(&mut self.panel_gesture) {
            self.editor.cancel();
        }
    }

    /// Commits a drag or a panel gesture in progress, so another edit can
    /// start, and pauses playback.
    pub(crate) fn end_gestures(&mut self) {
        self.pause();
        self.finish_timeline_drag();
        self.finish_curves_drag();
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

    /// Deletes the selected vertices (path editing), the selected nodes, or
    /// the selected artboard.
    pub fn delete_selection(&mut self) {
        self.cancel_gestures();
        let selection = self.editor.selection().clone();
        let result = if !selection.keys.is_empty() {
            self.editor
                .apply("Delete keys", |tx| tx.delete_keys(&selection.keys))
        } else if let (Some(node), false) = (self.edit_path, selection.vertices.is_empty()) {
            self.editor.apply("Delete points", |tx| {
                tx.delete_vertices(node, &selection.vertices)
            })
        } else if !selection.nodes.is_empty() {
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

    /// Copies the selected nodes with their subtrees and tracks. Returns
    /// how many top-level nodes were copied (0 leaves the clipboard as it
    /// was).
    pub fn copy_nodes(&mut self) -> usize {
        let clip = Clipboard::copy(self.editor.doc(), &self.editor.selection().nodes);
        if clip.is_empty() {
            return 0;
        }
        self.clipboard = clip;
        self.last_copied = Copied::Nodes;
        self.clipboard.len()
    }

    /// True when there are copied nodes to paste.
    pub fn can_paste_nodes(&self) -> bool {
        !self.clipboard.is_empty()
    }

    /// Ctrl/Cmd+C: the selected keys (Animate mode), else the selected
    /// nodes. Returns what was copied and how many (`None`: nothing).
    pub fn copy(&mut self) -> Option<(&'static str, usize)> {
        if self.anim.on && !self.editor.selection().keys.is_empty() {
            let n = self.copy_keys();
            return (n > 0).then_some(("keys", n));
        }
        let n = self.copy_nodes();
        (n > 0).then_some(("nodes", n))
    }

    /// Ctrl/Cmd+V: pastes what was copied last.
    pub fn paste(&mut self) {
        match self.last_copied {
            Copied::Keys if !self.anim.on => self.say("Switch to Animate mode to paste keys."),
            Copied::Keys => self.paste_keys(),
            Copied::Nodes => self.paste_nodes(),
            Copied::Nothing => {}
        }
    }

    /// Pastes copied nodes right above the first selected node, else on top
    /// of the selected or active artboard (or the one they came from). In
    /// the artboard they came from they keep their tracks. They become the
    /// selection.
    pub fn paste_nodes(&mut self) {
        self.end_gestures();
        if self.clipboard.is_empty() {
            return;
        }
        let doc = self.editor.doc();
        let selection = self.editor.selection();
        let anchor = selection
            .nodes
            .first()
            .copied()
            .filter(|&n| doc.is_live_node(n));
        let target = match anchor {
            Some(n) => {
                let node = &doc.nodes[n];
                let at = doc
                    .siblings(node.artboard, node.parent)
                    .iter()
                    .position(|&k| k == n)
                    .expect("attached");
                Some((node.artboard, node.parent, at + 1))
            }
            None => selection
                .artboard
                .or(doc.meta.active_artboard)
                .or(self.clipboard.artboard)
                .filter(|&a| doc.artboard(a).is_some_and(|a| a.attached))
                .or_else(|| doc.artboards().next().map(|(k, _)| k))
                .map(|a| (a, None, doc.artboards[a].children.len())),
        };
        let Some((artboard, parent, index)) = target else {
            self.say("Add an artboard to paste into.");
            return;
        };
        let clip = self.clipboard.clone();
        let result = self
            .editor
            .apply("Paste", |tx| tx.paste_nodes(&clip, artboard, parent, index));
        self.report(result);
    }

    /// Moves the selected vertices (path editing) or nodes by `d` canvas
    /// units, as one undo step.
    pub fn nudge(&mut self, d: [f32; 2]) {
        if self.drag.is_some() {
            return;
        }
        self.pause();
        if let Some(node) = self.edit_path {
            let refs = self.editor.selection().vertices.clone();
            if !refs.is_empty() {
                self.nudge_vertices(node, &refs, d);
                return;
            }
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

    /// Selects every vertex (path editing), else the siblings of the
    /// selection, or every top-level node.
    pub fn select_all(&mut self) {
        if let Some(node) = self.edit_path {
            let refs = self
                .vertex_points(node)
                .into_iter()
                .map(|(r, _)| r)
                .collect();
            self.editor.select(Selection::vertices(node, refs));
            return;
        }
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

    /// The topmost artboard containing a canvas point.
    fn artboard_at(&self, p: [f32; 2]) -> Option<ArtboardKey> {
        let doc = self.editor.doc();
        let all: Vec<_> = doc.artboards().collect();
        all.into_iter()
            .rev()
            .find(|(_, a)| artboard_rect(a).contains(p))
            .map(|(k, _)| k)
    }

    fn locked(&self, key: NodeKey) -> bool {
        let doc = self.editor.doc();
        std::iter::successors(Some(key), |&k| doc.node(k).and_then(|n| n.parent))
            .any(|k| doc.node(k).is_some_and(|n| n.data.locked))
    }

    fn is_path(&self, key: Option<NodeKey>) -> bool {
        key.and_then(|k| self.editor.doc().node(k))
            .is_some_and(|n| matches!(n.data.geometry, Geometry::Path { .. }))
            && key.is_some_and(|k| self.editor.doc().is_live_node(k))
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

    /// The selection's frame with handles: one node's box (rotated with it),
    /// or the canvas box of several unlocked nodes.
    fn frame(&self) -> Option<Frame> {
        let selection = self.editor.selection();
        match selection.nodes[..] {
            [] => None,
            [node] => {
                if self.locked(node) {
                    return None;
                }
                let rect = self.node_box(node)?;
                let m = self.camera.matrix() * self.node_matrix(node)?;
                (scale_of(&m) > 1e-6).then_some(Frame {
                    rect,
                    screen: m,
                    single: Some(node),
                })
            }
            _ => {
                let nodes: Vec<NodeKey> = self
                    .grabs(&selection.nodes)
                    .iter()
                    .map(|g| g.node)
                    .collect();
                let rect = nodes
                    .iter()
                    .filter_map(|&n| self.node_canvas_bounds(n))
                    .reduce(|a, b| a.union(&b))?;
                Some(Frame {
                    rect,
                    screen: self.camera.matrix(),
                    single: None,
                })
            }
        }
    }

    /// A resize or rotate drag for a handle under `pos`, if any.
    fn handle_drag(&self, pos: [f32; 2]) -> Option<Drag> {
        if self.tool != Tool::Select || self.space || self.edit_path.is_some() {
            return None;
        }
        let frame = self.frame()?;
        let rect = frame.rect;
        let m = frame.screen;
        let screen: Vec<[f32; 2]> = handle_points(&rect)
            .iter()
            .map(|&[x, y]| {
                let (x, y) = m.transform_point(x, y);
                [x, y]
            })
            .collect();
        let to_local = m.invert()?;
        let handle = screen
            .iter()
            .position(|&h| dist(h, pos) <= HANDLE_SIZE / 2.0 + 2.0);
        let (lx, ly) = to_local.transform_point(pos[0], pos[1]);
        let outside = !rect.contains([lx, ly]);
        let near_corner = screen
            .iter()
            .step_by(2)
            .any(|&c| dist(c, pos) <= ROTATE_ZONE);
        if handle.is_none() && !(outside && near_corner) {
            return None;
        }
        let local_center = [
            (rect.min[0] + rect.max[0]) / 2.0,
            (rect.min[1] + rect.max[1]) / 2.0,
        ];
        let (cx, cy) = m.transform_point(local_center[0], local_center[1]);
        let start_angle = (pos[1] - cy).atan2(pos[0] - cx);
        match frame.single {
            Some(node) => {
                let grab = self.grabs(&[node]).pop()?;
                let matrix = self.node_matrix(node)?;
                Some(match handle {
                    Some(handle) => Drag::Resize {
                        grab,
                        handle,
                        bounds: rect,
                        to_local,
                        matrix,
                        snap: None,
                    },
                    None => Drag::Rotate {
                        grab,
                        center: [cx, cy],
                        local_center,
                        start_angle,
                    },
                })
            }
            None => {
                let items: Vec<BoxItem> = self
                    .grabs(&self.editor.selection().nodes)
                    .into_iter()
                    .filter_map(|grab| {
                        Some(BoxItem {
                            local_box: self.node_box(grab.node)?,
                            matrix: self.node_matrix(grab.node)?,
                            grab,
                        })
                    })
                    .collect();
                Some(match handle {
                    Some(handle) => Drag::BoxResize {
                        items,
                        handle,
                        bounds: rect,
                        snap: None,
                    },
                    None => Drag::BoxRotate {
                        items,
                        center: [cx, cy],
                        canvas_center: local_center,
                        start_angle,
                    },
                })
            }
        }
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
                    data: self.editor.shown_data(n),
                    parent_inverse: linear.invert()?,
                    scale_only: self.anim.on,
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
        self.guide_overlay(&mut items);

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

        let editing = self.edit_path.is_some() || self.tool == Tool::Pen;
        if !editing {
            if let Some(frame) = self.frame() {
                let show_handles = !self.is_dragging() && self.tool == Tool::Select;
                if frame.single.is_some() || show_handles || self.is_dragging() {
                    items.push(stroke(
                        polygon(&corners(&frame.rect, &frame.screen)),
                        ACCENT,
                        1.0,
                    ));
                }
                if show_handles {
                    for [x, y] in handle_points(&frame.rect) {
                        let (x, y) = frame.screen.transform_point(x, y);
                        let half = HANDLE_SIZE / 2.0;
                        let square = snap_rect(Rect::new(x - half, y - half, x + half, y + half));
                        items.push(OverlayItem {
                            path: PathData::rect(square),
                            fill: Some(WHITE),
                            stroke: Some((ACCENT, 1.0)),
                        });
                    }
                }
            }
        }
        self.path_overlay(&mut items);
        self.draw_overlay(&mut items);

        match &self.drag {
            Some(Drag::Marquee { start, current, .. })
            | Some(Drag::VertexMarquee { start, current, .. }) => {
                items.push(OverlayItem {
                    path: PathData::rect(snap_rect(rect_of(*start, *current))),
                    fill: Some(ACCENT_FILL),
                    stroke: Some((ACCENT, 1.0)),
                });
            }
            _ => {}
        }

        for mark in &self.snap_marks {
            match *mark {
                SnapMark::Line(a, b) => {
                    let (a, b) = (self.camera.to_screen(a), self.camera.to_screen(b));
                    items.push(stroke(segment(crisp(a), crisp(b)), SNAP, 1.0));
                }
                SnapMark::Point(p) => {
                    let [x, y] = self.camera.to_screen(p);
                    let mut path = PathData::default();
                    path.move_to([x - 4.0, y - 4.0]);
                    path.line_to([x + 4.0, y + 4.0]);
                    path.move_to([x - 4.0, y + 4.0]);
                    path.line_to([x + 4.0, y - 4.0]);
                    items.push(stroke(path, SNAP, 1.0));
                }
            }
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

fn guide_axis(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
    }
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

fn crisp(p: [f32; 2]) -> [f32; 2] {
    [p[0].round() + 0.5, p[1].round() + 0.5]
}

fn stroke(path: PathData, color: Rgba8, width: f32) -> OverlayItem {
    OverlayItem {
        path,
        fill: None,
        stroke: Some((color, width)),
    }
}

fn segment(a: [f32; 2], b: [f32; 2]) -> PathData {
    let mut path = PathData::default();
    path.move_to(a);
    path.line_to(b);
    path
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

/// A small square or circle centered on `p` (screen).
fn marker(p: [f32; 2], size: f32, round: bool) -> PathData {
    let half = size / 2.0;
    if round {
        let circle = build_path(&Shape::Ellipse { w: size, h: size }).expect("a shape");
        crate::geom::map_path(&circle, &Mat2D::translate(p[0], p[1]))
    } else {
        PathData::rect(Rect::new(
            p[0] - half,
            p[1] - half,
            p[0] + half,
            p[1] + half,
        ))
    }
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

/// Scale factors for dragging `handle` of box `b` to `q`, keeping the
/// opposite handle (returned as the anchor) fixed.
fn box_factors(b: &Rect, handle: usize, q: [f32; 2], keep_aspect: bool) -> (f32, f32, [f32; 2]) {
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
    (floor(sx), floor(sy), a)
}

/// `data` resized by dragging `handle` of its geometry box `b` to `q`
/// (geometry space), keeping the opposite handle fixed.
fn resized(grab: &Grab, b: &Rect, handle: usize, q: [f32; 2], keep_aspect: bool) -> NodeData {
    let (sx, sy, a) = box_factors(b, handle, q, keep_aspect);
    scaled_about(grab, b, a, sx, sy)
}

/// The grabbed data scaled by `(sx, sy)` about `a`, in its geometry space
/// (`b` is its geometry box).
fn scaled_about(grab: &Grab, b: &Rect, a: [f32; 2], sx: f32, sy: f32) -> NodeData {
    let scale_about = |p: [f32; 2]| [a[0] + (p[0] - a[0]) * sx, a[1] + (p[1] - a[1]) * sy];
    let data = &grab.data;
    let mut out = data.clone();
    let t = data.transform;
    let mut scale = Geometry::Group;
    let geometry = if grab.scale_only {
        &mut scale
    } else {
        &mut out.geometry
    };
    match geometry {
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

fn box_center(item: &BoxItem) -> ([f32; 2], [f32; 2]) {
    let b = &item.local_box;
    let local = [(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0];
    let (x, y) = item.matrix.transform_point(local[0], local[1]);
    (local, [x, y])
}

/// `data` moved by `d` canvas units.
fn shifted(item: &BoxItem, mut data: NodeData, d: [f32; 2]) -> NodeData {
    let (dx, dy) = item.grab.parent_inverse.transform_point(d[0], d[1]);
    data.transform.x += dx;
    data.transform.y += dy;
    data
}

/// A multi-selection item scaled by `(sx, sy)` about canvas point `anchor`:
/// its center moves with the scale; its own axes take the factors exactly
/// when they line up with the canvas, else the projected factors.
fn box_scaled(item: &BoxItem, anchor: [f32; 2], sx: f32, sy: f32) -> NodeData {
    const E: f32 = 1e-4;
    let m = &item.matrix;
    let (lx, ly) = if m.b.abs() < E && m.c.abs() < E {
        (sx, sy)
    } else if m.a.abs() < E && m.d.abs() < E {
        (sy, sx)
    } else {
        let ux = m.a.hypot(m.b).max(1e-9);
        let uy = m.c.hypot(m.d).max(1e-9);
        (
            (sx * m.a / ux).hypot(sy * m.b / ux),
            (sx * m.c / uy).hypot(sy * m.d / uy),
        )
    };
    let (local, center) = box_center(item);
    let data = scaled_about(&item.grab, &item.local_box, local, lx, ly);
    let target = [
        anchor[0] + (center[0] - anchor[0]) * sx,
        anchor[1] + (center[1] - anchor[1]) * sy,
    ];
    shifted(item, data, [target[0] - center[0], target[1] - center[1]])
}

/// A multi-selection item rotated by `delta` degrees around canvas point
/// `pivot`.
fn box_rotated(item: &BoxItem, pivot: [f32; 2], delta: f32) -> NodeData {
    let (local, center) = box_center(item);
    // Under a mirrored parent, a clockwise turn on the canvas is a
    // counterclockwise one in the parent's space.
    let p = &item.grab.parent_inverse;
    let sign = if p.a * p.d - p.b * p.c < 0.0 {
        -1.0
    } else {
        1.0
    };
    let data = rotated(&item.grab.data, local, delta * sign);
    let (s, c) = delta.to_radians().sin_cos();
    let v = [center[0] - pivot[0], center[1] - pivot[1]];
    let target = [
        pivot[0] + v[0] * c - v[1] * s,
        pivot[1] + v[0] * s + v[1] * c,
    ];
    shifted(item, data, [target[0] - center[0], target[1] - center[1]])
}
