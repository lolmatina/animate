//! The timeline's key lanes (milestone 6 plan): rows, the time ruler, the
//! playhead, keys and segments as a display list the host replays on a
//! Canvas2D canvas, and the interactions on it (scrub, select, box select,
//! drag with frame snapping, copy and paste).
//!
//! Coordinates are CSS px from the lanes canvas's top-left corner. The time
//! ruler is the top [`TIMELINE_RULER`] px; rows follow, [`ROW_HEIGHT`] each,
//! scrolled by the host's track list.

use std::collections::{BTreeMap, HashSet};

use super::{CursorHint, Pointer, Workspace};
use crate::{Selection, keying::SAME_TIME, model::*};

/// Height of the time ruler (CSS px).
pub const TIMELINE_RULER: f32 = 24.0;
/// Height of a track list row (CSS px); the host's DOM rows match it.
pub const ROW_HEIGHT: f32 = 24.0;
/// Space left of time 0 and right of the end when fitted (CSS px).
const PAD: f32 = 12.0;
/// How close the pointer must be to a key (CSS px).
const KEY_HIT: f32 = 6.0;
/// Half the size of a key mark (CSS px).
const KEY_SIZE: f32 = 6.0;
/// Pointer travel before a press becomes a drag (CSS px).
const DRAG_THRESHOLD: f32 = 3.0;
/// Least space between labeled ticks (CSS px).
const LABEL_SPACING: f32 = 50.0;
/// Zoom limits, in CSS px per frame.
const MIN_FRAME_WIDTH: f32 = 0.05;
const MAX_FRAME_WIDTH: f32 = 64.0;

/// What an item is colored as; the host maps roles to theme colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineRole {
    Background,
    /// The time ruler's background.
    Ruler,
    Border,
    Tick,
    Text,
    /// Rows of selected layers.
    RowSelected,
    /// Time past the animation's end.
    PastEnd,
    /// The bar between two keys of a track.
    Segment,
    Key,
    KeySelected,
    Playhead,
    /// The box select rectangle (filled and outlined).
    Marquee,
    /// The curve editor's value grid lines.
    Grid,
    /// A curve of a property other than X and Y.
    Curve,
    CurveX,
    CurveY,
    /// Ease handles and their lines.
    Handle,
    /// The box a flat segment's ease is shown in.
    FlatBox,
}

impl TimelineRole {
    pub fn name(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Ruler => "ruler",
            Self::Border => "border",
            Self::Tick => "tick",
            Self::Text => "text",
            Self::RowSelected => "row-selected",
            Self::PastEnd => "past-end",
            Self::Segment => "segment",
            Self::Key => "key",
            Self::KeySelected => "key-selected",
            Self::Playhead => "playhead",
            Self::Marquee => "marquee",
            Self::Grid => "grid",
            Self::Curve => "curve",
            Self::CurveX => "curve-x",
            Self::CurveY => "curve-y",
            Self::Handle => "handle",
            Self::FlatBox => "flat-box",
        }
    }
}

/// How a key is drawn: by the ease of the segment it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyShape {
    /// Linear.
    Diamond,
    /// Hold.
    Square,
    /// Cubic.
    Circle,
}

impl KeyShape {
    pub(crate) fn of(ease: Ease) -> Self {
        match ease {
            Ease::Linear => Self::Diamond,
            Ease::Hold => Self::Square,
            Ease::Cubic(_) => Self::Circle,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Diamond => "diamond",
            Self::Square => "square",
            Self::Circle => "circle",
        }
    }
}

/// One drawing command, in the lanes canvas's CSS px.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineItem {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        role: TimelineRole,
    },
    Line {
        from: [f32; 2],
        to: [f32; 2],
        dashed: bool,
        role: TimelineRole,
    },
    /// Left-aligned, vertically centered at `at`.
    Text {
        at: [f32; 2],
        text: String,
        role: TimelineRole,
    },
    /// A key mark centered at `at`, `size` px from center to edge.
    Key {
        at: [f32; 2],
        shape: KeyShape,
        size: f32,
        role: TimelineRole,
    },
    /// A cubic Bézier stroke (a straight line when the controls sit on the
    /// ends), `width` CSS px wide.
    Curve {
        from: [f32; 2],
        c1: [f32; 2],
        c2: [f32; 2],
        to: [f32; 2],
        dashed: bool,
        width: f32,
        role: TimelineRole,
    },
    /// An ease handle: a small circle centered at `at`.
    Handle { at: [f32; 2], role: TimelineRole },
}

impl std::fmt::Display for TimelineItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rect { x, y, w, h, role } => write!(f, "rect {x} {y} {w} {h} {}", role.name()),
            Self::Line {
                from,
                to,
                dashed,
                role,
            } => write!(
                f,
                "line {} {} {} {}{} {}",
                from[0],
                from[1],
                to[0],
                to[1],
                if *dashed { " dashed" } else { "" },
                role.name()
            ),
            Self::Text { at, text, role } => {
                write!(f, "text {} {} {text:?} {}", at[0], at[1], role.name())
            }
            Self::Key {
                at,
                shape,
                size,
                role,
            } => write!(
                f,
                "key {} {} {} {size} {}",
                at[0],
                at[1],
                shape.name(),
                role.name()
            ),
            Self::Curve {
                from,
                c1,
                c2,
                to,
                dashed,
                width,
                role,
            } => write!(
                f,
                "curve {} {} {} {} {} {} {} {}{} {width} {}",
                from[0],
                from[1],
                c1[0],
                c1[1],
                c2[0],
                c2[1],
                to[0],
                to[1],
                if *dashed { " dashed" } else { "" },
                role.name()
            ),
            Self::Handle { at, role } => write!(f, "handle {} {} {}", at[0], at[1], role.name()),
        }
    }
}

/// A row of the track list: a layer with tracks, or one of its tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineRow {
    pub node: NodeKey,
    pub prop: Option<PropPath>,
}

/// A copied key: its track and its time after the earliest copied key.
#[derive(Clone, Debug)]
struct ClipKey {
    node: NodeKey,
    prop: PropPath,
    dt: f32,
    v: KeyValue,
    ease: Ease,
}

enum TimelineDrag {
    Pending {
        start: [f32; 2],
        then: Box<TimelineDrag>,
        /// A Shift-press on a selected key deselects it if no drag follows.
        deselect: Vec<KeyId>,
    },
    Scrub,
    Keys {
        start: f32,
        ids: Vec<KeyId>,
    },
    Marquee {
        start: [f32; 2],
        current: [f32; 2],
        base: Vec<KeyId>,
    },
}

#[derive(Default)]
pub(crate) struct TimelineState {
    /// Lanes canvas size (CSS px).
    size: [f32; 2],
    /// Vertical scroll of the rows (CSS px), from the host's track list.
    scroll: f32,
    /// Time at the left padding edge, and CSS px per second.
    start: f32,
    pps: f32,
    /// The animation the view was fitted to.
    fitted: Option<AnimationKey>,
    /// Layers whose track rows are hidden.
    collapsed: HashSet<NodeKey>,
    drag: Option<TimelineDrag>,
    clipboard: Vec<ClipKey>,
    /// The lanes must be drawn again.
    pub(crate) dirty: bool,
}

/// Tick spacing in frames: the smallest 1, 2 or 5 × 10ⁿ frames that puts
/// labels at least [`LABEL_SPACING`] apart, and the minor step.
fn frame_steps(frame_width: f32) -> (i64, i64) {
    let min = f64::from(LABEL_SPACING / frame_width).max(1.0);
    let mut base = 10f64.powf(min.log10().floor()).max(1.0) as i64;
    loop {
        for m in [1, 2, 5] {
            let step = base * m;
            if step as f64 >= min {
                let minor = [10, 5, 2]
                    .into_iter()
                    .filter(|d| step % d == 0)
                    .map(|d| step / d)
                    .find(|&s| s as f32 * frame_width >= 5.0)
                    .unwrap_or(step);
                return (step, minor);
            }
        }
        base *= 10;
    }
}

impl Workspace {
    // ---- View ----

    /// Sets the lanes canvas size (CSS px).
    pub fn set_timeline_size(&mut self, width: f32, height: f32) {
        let resized = self.timeline.size[0] != width;
        self.timeline.size = [width, height];
        if resized {
            self.timeline.fitted = None;
            self.fit_timeline();
        }
        self.timeline.dirty = true;
    }

    /// Sets the rows' scroll position (the host's track list scrolls).
    pub fn set_timeline_scroll(&mut self, y: f32) {
        if self.timeline.scroll != y {
            self.timeline.scroll = y.max(0.0);
            self.timeline.dirty = true;
        }
    }

    /// Fits the animation's duration to the width once per animation and
    /// size.
    pub(crate) fn fit_timeline(&mut self) {
        let animation = self.animation();
        if self.timeline.fitted == animation && self.timeline.pps > 0.0 {
            return;
        }
        self.timeline.fitted = animation;
        let span = self.duration().max(1.0 / self.fps());
        let width = (self.timeline.size[0] - 2.0 * PAD).max(1.0);
        self.timeline.start = 0.0;
        self.timeline.pps = self.clamp_pps(width / span);
        self.timeline.dirty = true;
    }

    fn clamp_pps(&self, pps: f32) -> f32 {
        let fps = self.fps();
        pps.clamp(MIN_FRAME_WIDTH * fps, MAX_FRAME_WIDTH * fps)
    }

    /// Lanes x of time `t`.
    pub fn timeline_x(&self, t: f32) -> f32 {
        PAD + (t - self.timeline.start) * self.timeline.pps
    }

    /// Time at lanes x.
    pub fn timeline_time(&self, x: f32) -> f32 {
        self.timeline.start + (x - PAD) / self.timeline.pps.max(1e-6)
    }

    /// Ctrl/Cmd+wheel zooms time around `x`; otherwise `dx` pans it.
    pub fn timeline_wheel(&mut self, dx: f32, dy: f32, zoom: bool, x: f32) {
        self.fit_timeline();
        if zoom {
            let anchor = self.timeline_time(x);
            self.timeline.pps = self.clamp_pps(self.timeline.pps * (-dy * 0.01).exp());
            self.timeline.start = anchor - (x - PAD) / self.timeline.pps;
        } else {
            self.timeline.start += dx / self.timeline.pps;
        }
        let end = self.duration();
        self.timeline.start = self.timeline.start.clamp(0.0, end.max(0.0));
        self.timeline.dirty = true;
    }

    /// Shows or hides a layer's track rows (view state, not saved).
    pub fn set_timeline_expanded(&mut self, node: NodeKey, expanded: bool) {
        let changed = if expanded {
            self.timeline.collapsed.remove(&node)
        } else {
            self.timeline.collapsed.insert(node)
        };
        if changed {
            self.timeline.dirty = true;
            self.changes.timeline = true;
        }
    }

    pub fn is_timeline_expanded(&self, node: NodeKey) -> bool {
        !self.timeline.collapsed.contains(&node)
    }

    /// Asks for the lanes to be drawn again (theme change).
    pub fn mark_timeline_dirty(&mut self) {
        self.timeline.dirty = true;
    }

    /// The timeline must be drawn again (and forgets that it must).
    pub fn take_timeline_dirty(&mut self) -> bool {
        self.collect();
        std::mem::take(&mut self.timeline.dirty)
    }

    // ---- Rows ----

    /// The track list's rows: each layer with tracks in the shown
    /// animation, top-most first, followed by its tracks unless collapsed.
    pub fn timeline_rows(&self) -> Vec<TimelineRow> {
        let Some(animation) = self.animation() else {
            return Vec::new();
        };
        let doc = self.editor.doc();
        let anim = &doc.animations[animation];
        let mut by_node: BTreeMap<NodeKey, Vec<PropPath>> = BTreeMap::new();
        for t in &anim.tracks {
            by_node.entry(t.node).or_default().push(t.prop);
        }
        let mut rows = Vec::new();
        for node in doc.preorder(anim.artboard).into_iter().rev() {
            let Some(props) = by_node.get_mut(&node) else {
                continue;
            };
            props.sort();
            rows.push(TimelineRow { node, prop: None });
            if self.is_timeline_expanded(node) {
                rows.extend(props.iter().map(|&p| TimelineRow {
                    node,
                    prop: Some(p),
                }));
            }
        }
        rows
    }

    /// Keys shown on a row: a track's keys, or for a layer row one
    /// summary per distinct time (with the IDs of the keys at that time).
    fn row_keys(&self, row: TimelineRow) -> Vec<(f32, Vec<KeyId>, KeyShape)> {
        let Some(animation) = self.animation() else {
            return Vec::new();
        };
        let doc = self.editor.doc();
        if let Some(prop) = row.prop {
            return doc
                .track_keys(animation, row.node, prop)
                .unwrap_or_default()
                .iter()
                .map(|k| (k.t, vec![k.id], KeyShape::of(k.ease)))
                .collect();
        }
        let mut all: Vec<(f32, KeyId)> = doc.animations[animation]
            .tracks
            .iter()
            .filter(|t| t.node == row.node)
            .flat_map(|t| t.keys.iter().map(|k| (k.t, k.id)))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f32, Vec<KeyId>, KeyShape)> = Vec::new();
        for (t, id) in all {
            match out.last_mut() {
                Some(last) if (last.0 - t).abs() < SAME_TIME => last.1.push(id),
                _ => out.push((t, vec![id], KeyShape::Diamond)),
            }
        }
        out
    }

    fn row_center(&self, index: usize) -> f32 {
        TIMELINE_RULER + (index as f32 + 0.5) * ROW_HEIGHT - self.timeline.scroll
    }

    /// The keys under a lanes point: one key, or a layer row's summary.
    fn keys_at(&self, pos: [f32; 2]) -> Option<Vec<KeyId>> {
        self.key_hit(pos).map(|(_, ids)| ids)
    }

    /// Double-click on a key (or a layer row's summary): selects it with
    /// its layer and moves the playhead to it, for the inspector's key
    /// panel. Returns false when no key is under the point.
    pub fn timeline_double_click(&mut self, p: Pointer) -> bool {
        self.end_gestures();
        self.fit_timeline();
        let Some((t, ids)) = self.key_hit([p.x, p.y]) else {
            return false;
        };
        self.select_keys(ids);
        self.set_time(t);
        true
    }

    /// The time and keys under a lanes point.
    fn key_hit(&self, pos: [f32; 2]) -> Option<(f32, Vec<KeyId>)> {
        if pos[1] < TIMELINE_RULER {
            return None;
        }
        let index = ((pos[1] + self.timeline.scroll - TIMELINE_RULER) / ROW_HEIGHT).floor();
        let row = *self
            .timeline_rows()
            .get(index as usize)
            .filter(|_| index >= 0.0)?;
        self.row_keys(row)
            .into_iter()
            .map(|(t, ids, _)| ((self.timeline_x(t) - pos[0]).abs(), t, ids))
            .filter(|(d, _, _)| *d <= KEY_HIT)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, t, ids)| (t, ids))
    }

    /// Selects keys and, when there are any, the layers they belong to
    /// (so a paste goes back onto those layers, and the inspector and the
    /// curve editor show them). No keys: the layer selection stays.
    fn select_keys(&mut self, keys: Vec<KeyId>) {
        let mut selection = Selection {
            keys,
            ..self.editor.selection().clone()
        };
        let owners = self.key_owners(&selection.keys);
        if !owners.is_empty() {
            selection.nodes = owners;
            selection.artboard = None;
            selection.vertices.clear();
        }
        self.editor.select(selection);
        self.timeline.dirty = true;
    }

    /// The layers of `keys` in the shown animation, top-most first.
    fn key_owners(&self, keys: &[KeyId]) -> Vec<NodeKey> {
        let Some(animation) = self.animation() else {
            return Vec::new();
        };
        let doc = self.editor.doc();
        let wanted: HashSet<KeyId> = keys.iter().copied().collect();
        let owners: HashSet<NodeKey> = doc.animations[animation]
            .tracks
            .iter()
            .filter(|t| t.keys.iter().any(|k| wanted.contains(&k.id)))
            .map(|t| t.node)
            .collect();
        doc.preorder(doc.animations[animation].artboard)
            .into_iter()
            .rev()
            .filter(|n| owners.contains(n))
            .collect()
    }

    // ---- Pointer ----

    /// A press on the lanes: scrub in the ruler, select and drag keys, or
    /// start a box select.
    pub fn timeline_pointer_down(&mut self, p: Pointer) {
        self.end_gestures();
        self.fit_timeline();
        let pos = [p.x, p.y];
        if self.animation().is_none() {
            return;
        }
        if pos[1] < TIMELINE_RULER {
            self.set_time(self.timeline_time(pos[0]));
            self.timeline.drag = Some(TimelineDrag::Scrub);
            return;
        }
        let selected = self.editor.selection().keys.clone();
        if let Some(ids) = self.keys_at(pos) {
            let all_selected = ids.iter().all(|k| selected.contains(k));
            let mut deselect = Vec::new();
            let keys = if p.shift && all_selected {
                deselect = ids;
                selected
            } else if p.shift {
                let mut keys = selected;
                keys.extend(ids.iter().filter(|k| !keys.contains(k)).collect::<Vec<_>>());
                keys
            } else if all_selected {
                selected
            } else {
                ids
            };
            self.select_keys(keys.clone());
            self.timeline.drag = Some(TimelineDrag::Pending {
                start: pos,
                then: Box::new(TimelineDrag::Keys {
                    start: pos[0],
                    ids: keys,
                }),
                deselect,
            });
            return;
        }
        let base = if p.shift { selected } else { Vec::new() };
        self.select_keys(base.clone());
        self.timeline.drag = Some(TimelineDrag::Pending {
            start: pos,
            then: Box::new(TimelineDrag::Marquee {
                start: pos,
                current: pos,
                base,
            }),
            deselect: Vec::new(),
        });
    }

    pub fn timeline_pointer_move(&mut self, p: Pointer) {
        let pos = [p.x, p.y];
        let drag = match self.timeline.drag.take() {
            None => return,
            Some(TimelineDrag::Pending {
                start,
                then,
                deselect,
            }) => {
                let moved = (pos[0] - start[0]).hypot(pos[1] - start[1]) >= DRAG_THRESHOLD;
                if !moved {
                    self.timeline.drag = Some(TimelineDrag::Pending {
                        start,
                        then,
                        deselect,
                    });
                    return;
                }
                if matches!(*then, TimelineDrag::Keys { .. }) {
                    self.editor.begin("Move keys");
                }
                *then
            }
            Some(drag) => drag,
        };
        let drag = match drag {
            TimelineDrag::Scrub => {
                let t = self.timeline_time(pos[0]);
                self.set_time(t);
                TimelineDrag::Scrub
            }
            TimelineDrag::Keys { start, ids } => {
                let delta = (pos[0] - start) / self.timeline.pps;
                let fps = (!p.ctrl).then(|| self.fps());
                let result = self.editor.update(|tx| tx.move_keys(&ids, delta, 0.0, fps));
                self.report(result);
                TimelineDrag::Keys { start, ids }
            }
            TimelineDrag::Marquee { start, base, .. } => {
                let mut keys = base.clone();
                keys.extend(
                    self.keys_in(start, pos)
                        .into_iter()
                        .filter(|k| !base.contains(k)),
                );
                self.select_keys(keys);
                TimelineDrag::Marquee {
                    start,
                    current: pos,
                    base,
                }
            }
            pending @ TimelineDrag::Pending { .. } => pending,
        };
        self.timeline.drag = Some(drag);
        self.timeline.dirty = true;
    }

    pub fn timeline_pointer_up(&mut self, p: Pointer) {
        if self.timeline.drag.is_some() {
            self.timeline_pointer_move(p);
        }
        self.finish_timeline_drag();
    }

    /// Ends a timeline drag (a key drag commits as one undo step).
    pub(crate) fn finish_timeline_drag(&mut self) {
        match self.timeline.drag.take() {
            Some(TimelineDrag::Keys { .. }) => self.editor.commit(),
            Some(TimelineDrag::Pending { deselect, .. }) if !deselect.is_empty() => {
                let mut keys = self.editor.selection().keys.clone();
                keys.retain(|k| !deselect.contains(k));
                self.select_keys(keys);
            }
            _ => {}
        }
        self.timeline.dirty = true;
    }

    /// Cancels a timeline drag: a key drag is undone.
    pub(crate) fn cancel_timeline_drag(&mut self) -> bool {
        match self.timeline.drag.take() {
            Some(TimelineDrag::Keys { .. }) => {
                self.editor.cancel();
                self.timeline.dirty = true;
                true
            }
            Some(_) => {
                self.timeline.dirty = true;
                true
            }
            None => false,
        }
    }

    /// Keys whose marks lie in the rectangle between two lanes points.
    fn keys_in(&self, a: [f32; 2], b: [f32; 2]) -> Vec<KeyId> {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        let mut out = Vec::new();
        for (i, row) in self.timeline_rows().into_iter().enumerate() {
            let y = self.row_center(i);
            if y < y0 || y > y1 {
                continue;
            }
            for (t, ids, _) in self.row_keys(row) {
                let x = self.timeline_x(t);
                if x >= x0 && x <= x1 {
                    for id in ids {
                        if !out.contains(&id) {
                            out.push(id);
                        }
                    }
                }
            }
        }
        out
    }

    /// A right-click on the lanes: selects the key under the pointer unless
    /// it is selected already. Returns whether to show the keys' menu.
    pub fn timeline_context_menu(&mut self, p: Pointer) -> bool {
        self.cancel_timeline_drag();
        self.end_gestures();
        self.fit_timeline();
        if let Some(ids) = self.keys_at([p.x, p.y]) {
            let selected = &self.editor.selection().keys;
            if !ids.iter().all(|k| selected.contains(k)) {
                self.select_keys(ids);
            }
        }
        !self.editor.selection().keys.is_empty()
    }

    pub fn timeline_cursor(&self, x: f32, y: f32) -> CursorHint {
        match &self.timeline.drag {
            Some(TimelineDrag::Keys { .. }) => CursorHint::Move,
            _ if y < TIMELINE_RULER => CursorHint::Default,
            _ if self.keys_at([x, y]).is_some() => CursorHint::Move,
            _ => CursorHint::Default,
        }
    }

    // ---- Copy and paste ----

    /// Copies the selected keys of the shown animation. Returns how many.
    pub fn copy_keys(&mut self) -> usize {
        let Some(animation) = self.animation() else {
            return 0;
        };
        let selected: HashSet<KeyId> = self.editor.selection().keys.iter().copied().collect();
        let mut clip = Vec::new();
        for t in &self.editor.doc().animations[animation].tracks {
            for k in t.keys.iter().filter(|k| selected.contains(&k.id)) {
                clip.push(ClipKey {
                    node: t.node,
                    prop: t.prop,
                    dt: k.t,
                    v: k.v,
                    ease: k.ease,
                });
            }
        }
        let first = clip.iter().map(|k| k.dt).fold(f32::INFINITY, f32::min);
        for k in &mut clip {
            k.dt -= first;
        }
        if clip.is_empty() {
            return 0;
        }
        self.timeline.clipboard = clip;
        self.last_copied = super::Copied::Keys;
        self.timeline.clipboard.len()
    }

    /// Pastes copied keys at the playhead, onto the one selected layer when
    /// they came from one other layer, else onto their own layers. Pasted
    /// keys replace keys at the same times and become the selection.
    pub fn paste_keys(&mut self) {
        self.end_gestures();
        let Some(animation) = self.animation() else {
            return;
        };
        if self.timeline.clipboard.is_empty() {
            return;
        }
        let clip = self.timeline.clipboard.clone();
        let sources: HashSet<NodeKey> = clip.iter().map(|k| k.node).collect();
        let target = match (&self.editor.selection().nodes[..], sources.len()) {
            ([n], 1) => Some(*n),
            _ => None,
        };
        let fps = self.fps();
        let time = self.time();
        let result = self.editor.apply("Paste keys", |tx| {
            let mut pasted = Vec::new();
            for k in &clip {
                let node = target.unwrap_or(k.node);
                let t = ((time + k.dt) * fps).round() / fps;
                let id = tx.set_key(animation, node, k.prop, t, k.v, k.ease)?;
                pasted.push(id);
            }
            tx.selection.keys = pasted;
            Ok(())
        });
        self.report(result);
        self.timeline.dirty = true;
    }

    // ---- Display list ----

    /// The lanes' display list.
    pub fn timeline_items(&mut self) -> Vec<TimelineItem> {
        self.fit_timeline();
        let [width, height] = self.timeline.size;
        let mut items = vec![TimelineItem::Rect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
            role: TimelineRole::Background,
        }];
        let Some(animation) = self.animation() else {
            return items;
        };
        let duration = self.duration();
        let selected_nodes: HashSet<NodeKey> =
            self.editor.selection().nodes.iter().copied().collect();
        let selected_keys: HashSet<KeyId> = self.editor.selection().keys.iter().copied().collect();
        let rows = self.timeline_rows();

        // Rows of selected layers.
        for (i, row) in rows.iter().enumerate() {
            let y = self.row_center(i) - ROW_HEIGHT / 2.0;
            if y + ROW_HEIGHT < TIMELINE_RULER || y > height {
                continue;
            }
            if selected_nodes.contains(&row.node) {
                items.push(TimelineItem::Rect {
                    x: 0.0,
                    y,
                    w: width,
                    h: ROW_HEIGHT,
                    role: TimelineRole::RowSelected,
                });
            }
        }
        // Past the end.
        let end = crisp(self.timeline_x(duration));
        if end < width {
            items.push(TimelineItem::Rect {
                x: end.max(0.0),
                y: TIMELINE_RULER,
                w: width - end.max(0.0),
                h: height - TIMELINE_RULER,
                role: TimelineRole::PastEnd,
            });
        }
        // Segments and keys.
        let doc = self.editor.doc();
        for (i, row) in rows.iter().enumerate() {
            let y = self.row_center(i);
            if y + ROW_HEIGHT / 2.0 < TIMELINE_RULER || y - ROW_HEIGHT / 2.0 > height {
                continue;
            }
            let keys = self.row_keys(*row);
            if let Some(prop) = row.prop {
                let track = doc
                    .track_keys(animation, row.node, prop)
                    .unwrap_or_default();
                for pair in track.windows(2) {
                    let (a, b) = (self.timeline_x(pair[0].t), self.timeline_x(pair[1].t));
                    if b < 0.0 || a > width || b - a < 1.0 {
                        continue;
                    }
                    items.push(TimelineItem::Line {
                        from: [a, crisp(y)],
                        to: [b, crisp(y)],
                        dashed: pair[0].ease == Ease::Hold,
                        role: TimelineRole::Segment,
                    });
                }
            }
            for (t, ids, shape) in keys {
                let x = self.timeline_x(t);
                if x < -KEY_SIZE || x > width + KEY_SIZE {
                    continue;
                }
                let selected = ids.iter().all(|k| selected_keys.contains(k));
                items.push(TimelineItem::Key {
                    at: [x, y],
                    shape,
                    size: if row.prop.is_some() {
                        KEY_SIZE
                    } else {
                        KEY_SIZE - 1.5
                    },
                    role: if selected {
                        TimelineRole::KeySelected
                    } else {
                        TimelineRole::Key
                    },
                });
            }
        }
        self.push_time_ruler(&mut items, width, height);
        // Box select.
        if let Some(TimelineDrag::Marquee { start, current, .. }) = &self.timeline.drag {
            items.push(TimelineItem::Rect {
                x: start[0].min(current[0]),
                y: start[1].min(current[1]),
                w: (start[0] - current[0]).abs(),
                h: (start[1] - current[1]).abs(),
                role: TimelineRole::Marquee,
            });
        }
        self.push_playhead(&mut items, width, height);
        items
    }

    /// The time ruler in frames, its bottom border and the end line (the
    /// lanes and the curve editor share them).
    pub(crate) fn push_time_ruler(&self, items: &mut Vec<TimelineItem>, width: f32, height: f32) {
        let fps = self.fps();
        let end = crisp(self.timeline_x(self.duration()));
        items.push(TimelineItem::Rect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: TIMELINE_RULER,
            role: TimelineRole::Ruler,
        });
        let frame_width = self.timeline.pps / fps;
        let (step, minor) = frame_steps(frame_width);
        let first = (self.timeline_time(0.0) * fps / minor as f32).floor() as i64;
        let last = (self.timeline_time(width) * fps / minor as f32).ceil() as i64;
        for i in first.max(0)..=last {
            let frame = i * minor;
            let x = crisp(self.timeline_x(frame as f32 / fps));
            if x < 0.0 || x > width {
                continue;
            }
            if frame % step == 0 {
                items.push(TimelineItem::Line {
                    from: [x, TIMELINE_RULER - 10.0],
                    to: [x, TIMELINE_RULER],
                    dashed: false,
                    role: TimelineRole::Tick,
                });
                items.push(TimelineItem::Text {
                    at: [x + 3.0, TIMELINE_RULER / 2.0 - 3.0],
                    text: frame.to_string(),
                    role: TimelineRole::Text,
                });
            } else {
                items.push(TimelineItem::Line {
                    from: [x, TIMELINE_RULER - 4.0],
                    to: [x, TIMELINE_RULER],
                    dashed: false,
                    role: TimelineRole::Tick,
                });
            }
        }
        items.push(TimelineItem::Line {
            from: [0.0, TIMELINE_RULER - 0.5],
            to: [width, TIMELINE_RULER - 0.5],
            dashed: false,
            role: TimelineRole::Border,
        });
        // The end of the animation in the ruler.
        if end >= 0.0 && end <= width {
            items.push(TimelineItem::Line {
                from: [end, 0.0],
                to: [end, height],
                dashed: false,
                role: TimelineRole::Border,
            });
        }
    }

    /// The playhead: a line and a handle in the ruler.
    pub(crate) fn push_playhead(&self, items: &mut Vec<TimelineItem>, width: f32, height: f32) {
        let x = crisp(self.timeline_x(self.time()));
        if (0.0..=width).contains(&x) {
            items.push(TimelineItem::Line {
                from: [x, 0.0],
                to: [x, height],
                dashed: false,
                role: TimelineRole::Playhead,
            });
            items.push(TimelineItem::Rect {
                x: x - 4.5,
                y: 2.0,
                w: 9.0,
                h: TIMELINE_RULER - 8.0,
                role: TimelineRole::Playhead,
            });
        }
    }

    /// Whether a layer has a key at the playhead on `prop` (track list
    /// toggles).
    pub fn key_here(&self, node: NodeKey, prop: PropPath) -> bool {
        let Some(animation) = self.animation() else {
            return false;
        };
        let time = self.time();
        self.editor
            .doc()
            .track_keys(animation, node, prop)
            .is_some_and(|keys| keys.iter().any(|k| (k.t - time).abs() < SAME_TIME))
    }
}

/// Pixel-crisp coordinate for a 1 px line.
pub(super) fn crisp(v: f32) -> f32 {
    v.round() + 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_steps_keep_labels_apart() {
        // 6 px per frame: labels every 10 frames, a tick on every frame.
        assert_eq!(frame_steps(6.0), (10, 1));
        assert_eq!(frame_steps(3.0), (20, 2));
        assert_eq!(frame_steps(60.0), (1, 1));
        assert_eq!(frame_steps(1.0), (50, 5));
        let (step, minor) = frame_steps(0.05);
        assert!(step as f32 * 0.05 >= LABEL_SPACING && minor >= 1);
    }
}
