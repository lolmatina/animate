//! The curve editor (milestone 7 plan): a value graph of the shown number
//! tracks as a display list the host replays on the Curves panel's
//! Canvas2D canvas, and the interactions on it (scrub, select, box select,
//! key drags in time and value, ease handle drags, pan, zoom, fit).
//!
//! Coordinates are CSS px from the curves canvas's top-left corner. The
//! time ruler is the top [`CURVES_RULER`] px. The time axis is the
//! timeline's (one view for both panels); the value axis is the graph's
//! own, values growing upward.
//!
//! A cubic ease `(x1, y1, x2, y2)` on a segment from `(t0, v0)` to
//! `(t1, v1)` is the BÃ©zier with controls `(t0 + x1Â·Î”t, v0 + y1Â·Î”v)` and
//! `(t0 + x2Â·Î”t, v0 + y2Â·Î”v)`, and screen space is an affine map of
//! (time, value), so each segment is drawn as one cubic with no sampling.

use std::collections::HashSet;

use super::{
    CursorHint, Pointer, Workspace,
    timeline::{KeyShape, TIMELINE_RULER, TimelineItem, TimelineRole, crisp},
};
use crate::{Selection, easing::LINEAR_AS_CUBIC, model::*};

/// Height of the curves canvas's time ruler (CSS px), as the lanes'.
pub const CURVES_RULER: f32 = TIMELINE_RULER;
/// Height of a flat segment's ease box (CSS px).
pub const FLAT_BOX: f32 = 48.0;
/// How close the pointer must be to a key or a handle (CSS px).
const HIT: f32 = 6.0;
/// How close the pointer must be to a curve (CSS px).
const CURVE_HIT: f32 = 4.0;
/// Half the size of a key mark (CSS px).
const KEY_SIZE: f32 = 5.0;
/// Space kept above and below the values when fitted (CSS px).
const FIT_PAD: f32 = 16.0;
/// Least space between labeled value lines (CSS px).
const LABEL_SPACING: f32 = 30.0;
/// Pointer travel before a press becomes a drag (CSS px).
const DRAG_THRESHOLD: f32 = 3.0;
/// Value zoom limits, in CSS px per value unit.
const MIN_PPV: f32 = 1e-4;
const MAX_PPV: f32 = 1e6;

/// A track the graph can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CurveTrack {
    pub node: NodeKey,
    pub prop: PropPath,
}

impl CurveTrack {
    /// The curve's color role: X red, Y green, the rest neutral.
    pub fn role(self) -> TimelineRole {
        match self.prop {
            PropPath::X => TimelineRole::CurveX,
            PropPath::Y => TimelineRole::CurveY,
            _ => TimelineRole::Curve,
        }
    }
}

/// Which handle of a segment's ease.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleSide {
    /// `(x1, y1)`, next to the segment's first key.
    Out,
    /// `(x2, y2)`, next to its second key.
    In,
}

/// A segment's ends and how its handles map to the screen, kept for the
/// length of a handle drag.
#[derive(Clone, Copy, Debug)]
struct SegmentFrame {
    t0: f32,
    v0: f32,
    t1: f32,
    v1: f32,
    /// Shown in the flat box; `line_y` is the box's bottom edge.
    flat: bool,
    line_y: f32,
}

/// One segment of a shown track, in screen space.
struct Segment {
    /// The key it starts at (holds the ease) and the one it ends at.
    k0: Key,
    k1: Key,
    p0: [f32; 2],
    p3: [f32; 2],
    /// The drawn curve's controls (on the ends for a straight line).
    c1: [f32; 2],
    c2: [f32; 2],
    flat: bool,
    /// The ease as cubic numbers (Linear at the thirds); `None` for Hold.
    cubic: Option<[f32; 4]>,
    /// Handle positions: in value space, or in the flat box.
    h1: [f32; 2],
    h2: [f32; 2],
}

impl Segment {
    fn frame(&self) -> SegmentFrame {
        SegmentFrame {
            t0: self.k0.t,
            v0: number(self.k0.v),
            t1: self.k1.t,
            v1: number(self.k1.v),
            flat: self.flat,
            line_y: self.p0[1],
        }
    }

    /// The drawn path as polyline points (for hit testing).
    fn points(&self) -> Vec<[f32; 2]> {
        if self.cubic.is_none() {
            // Hold: flat to the next key, then a step.
            return vec![self.p0, [self.p3[0], self.p0[1]], self.p3];
        }
        (0..=16)
            .map(|i| cubic_point(self.p0, self.c1, self.c2, self.p3, i as f32 / 16.0))
            .collect()
    }
}

enum CurvesHit {
    Key(KeyId),
    Handle {
        key: KeyId,
        side: HandleSide,
        frame: SegmentFrame,
        ease: [f32; 4],
    },
    /// A segment: its two keys.
    Curve(KeyId, KeyId),
}

enum CurvesDrag {
    Pending {
        start: [f32; 2],
        then: Box<CurvesDrag>,
        /// A Shift-press on selected keys deselects them if no drag follows.
        deselect: Vec<KeyId>,
    },
    Scrub,
    Pan {
        last: [f32; 2],
    },
    Keys {
        start: [f32; 2],
        ids: Vec<KeyId>,
    },
    Handle {
        key: KeyId,
        side: HandleSide,
        frame: SegmentFrame,
        /// The ease when the drag started (Linear as the thirds).
        ease: [f32; 4],
    },
    Marquee {
        start: [f32; 2],
        current: [f32; 2],
        base: Vec<KeyId>,
    },
}

impl CurvesDrag {
    fn is_gesture(&self) -> bool {
        matches!(self, Self::Keys { .. } | Self::Handle { .. })
    }
}

#[derive(Default)]
pub(crate) struct CurvesState {
    /// Curves canvas size (CSS px); zero while the panel is hidden.
    size: [f32; 2],
    /// The value at the bottom of the ruler, and CSS px per value unit.
    v_top: f32,
    ppv: f32,
    /// The shown tracks the value view was fitted to.
    fitted: Option<Vec<CurveTrack>>,
    /// Tracks picked in the track list (view state, not undoable).
    tracks: Vec<CurveTrack>,
    /// The node selection the track pick belongs to.
    nodes: Vec<NodeKey>,
    drag: Option<CurvesDrag>,
}

fn number(v: KeyValue) -> f32 {
    match v {
        KeyValue::Number(n) => n,
        KeyValue::Color(_) => 0.0,
    }
}

fn is_flat(v0: f32, v1: f32) -> bool {
    (v1 - v0).abs() <= 1e-6 * v0.abs().max(1.0)
}

fn cubic_point(p0: [f32; 2], c1: [f32; 2], c2: [f32; 2], p3: [f32; 2], s: f32) -> [f32; 2] {
    let r = 1.0 - s;
    let (a, b, c, d) = (r * r * r, 3.0 * r * r * s, 3.0 * r * s * s, s * s * s);
    [
        a * p0[0] + b * c1[0] + c * c2[0] + d * p3[0],
        a * p0[1] + b * c1[1] + c * c2[1] + d * p3[1],
    ]
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Distance from `p` to the segment `a`â€“`b`.
fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let s = if len2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(p, [a[0] + s * d[0], a[1] + s * d[1]])
}

/// Value grid spacing: the smallest 1, 2 or 5 Ã— 10â¿ value units that puts
/// labels at least [`LABEL_SPACING`] apart, and the decimals to show.
fn value_step(ppv: f32) -> (f64, usize) {
    let min = f64::from(LABEL_SPACING / ppv);
    let base = 10f64.powf(min.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| base * m)
        .find(|&s| s >= min * (1.0 - 1e-9))
        .unwrap_or(base * 10.0);
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    (step, decimals)
}

fn value_label(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        // No "-0".
        s.trim_start_matches('-').to_owned()
    } else {
        s
    }
}

impl Workspace {
    // ---- Tracks ----

    /// Every track of the shown animation in track list order (layers top
    /// first, then property order), collapsed layers included.
    fn ordered_tracks(&self) -> Vec<CurveTrack> {
        let Some(animation) = self.animation() else {
            return Vec::new();
        };
        let doc = self.editor.doc();
        let anim = &doc.animations[animation];
        let mut out = Vec::new();
        for node in doc.preorder(anim.artboard).into_iter().rev() {
            let mut props: Vec<PropPath> = anim
                .tracks
                .iter()
                .filter(|t| t.node == node)
                .map(|t| t.prop)
                .collect();
            props.sort();
            out.extend(props.into_iter().map(|prop| CurveTrack { node, prop }));
        }
        out
    }

    /// The tracks the graph shows: the picked tracks, or with none picked
    /// every track of the selected layers; color tracks are left out (their
    /// number is returned too).
    pub fn curve_tracks(&self) -> (Vec<CurveTrack>, usize) {
        let all = self.ordered_tracks();
        let picked: Vec<CurveTrack> = all
            .iter()
            .copied()
            .filter(|t| self.curves.tracks.contains(t))
            .collect();
        let chosen = if picked.is_empty() {
            let nodes = &self.editor.selection().nodes;
            all.into_iter()
                .filter(|t| nodes.contains(&t.node))
                .collect()
        } else {
            picked
        };
        let colors = chosen.iter().filter(|t| t.prop.is_color()).count();
        let numbers = chosen.into_iter().filter(|t| !t.prop.is_color()).collect();
        (numbers, colors)
    }

    /// Picks a track in the track list for the graph; `toggle` adds or
    /// removes it (Shift or Ctrl/Cmd-click), otherwise it is the only one.
    pub fn select_track(&mut self, node: NodeKey, prop: PropPath, toggle: bool) {
        let track = CurveTrack { node, prop };
        if toggle {
            match self.curves.tracks.iter().position(|&t| t == track) {
                Some(i) => {
                    self.curves.tracks.remove(i);
                }
                None => self.curves.tracks.push(track),
            }
        } else {
            self.curves.tracks = vec![track];
        }
        self.curves.nodes = self.editor.selection().nodes.clone();
        self.timeline.dirty = true;
        self.changes.timeline = true;
    }

    /// Selects every key of a track (a click on the Curves panel's legend).
    pub fn select_curve_keys(&mut self, node: NodeKey, prop: PropPath) {
        self.end_gestures();
        let ids = self
            .track_keys_of(CurveTrack { node, prop })
            .iter()
            .map(|k| k.id)
            .collect();
        self.set_key_selection(ids);
    }

    /// The track is picked in the track list.
    pub fn is_track_selected(&self, node: NodeKey, prop: PropPath) -> bool {
        self.curves.tracks.contains(&CurveTrack { node, prop })
    }

    /// A new node selection drops the track pick.
    pub(crate) fn curves_selection_changed(&mut self) {
        let nodes = &self.editor.selection().nodes;
        if *nodes != self.curves.nodes {
            self.curves.nodes = nodes.clone();
            self.curves.tracks.clear();
        }
    }

    fn track_keys_of(&self, track: CurveTrack) -> Vec<Key> {
        self.animation()
            .and_then(|a| self.editor.doc().track_keys(a, track.node, track.prop))
            .map(<[Key]>::to_vec)
            .unwrap_or_default()
    }

    // ---- View ----

    /// Sets the curves canvas size (CSS px); zero while the panel is hidden.
    pub fn set_curves_size(&mut self, width: f32, height: f32) {
        if self.curves.size[1] != height {
            self.curves.fitted = None;
        }
        self.curves.size = [width, height];
        self.timeline.dirty = true;
    }

    pub fn curves_size(&self) -> [f32; 2] {
        self.curves.size
    }

    /// Screen y of value `v`.
    pub fn curves_y(&self, v: f32) -> f32 {
        CURVES_RULER + (self.curves.v_top - v) * self.curves.ppv
    }

    /// Value at screen y.
    pub fn curves_value(&self, y: f32) -> f32 {
        self.curves.v_top - (y - CURVES_RULER) / self.curves.ppv.max(MIN_PPV)
    }

    /// Fits the value axis once per set of shown tracks and size.
    fn ensure_curves_fit(&mut self) {
        let (shown, _) = self.curve_tracks();
        if self.curves.fitted.as_ref() != Some(&shown) || self.curves.ppv <= 0.0 {
            self.fit_curves_to(&shown);
        }
    }

    /// Frames the shown tracks' values (and their handles) between the top
    /// and bottom of the graph.
    pub fn fit_curves(&mut self) {
        self.fit_timeline();
        let (shown, _) = self.curve_tracks();
        self.fit_curves_to(&shown);
    }

    fn fit_curves_to(&mut self, shown: &[CurveTrack]) {
        let height = self.curves.size[1];
        if height <= CURVES_RULER {
            return;
        }
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut flat = false;
        for &track in shown {
            let keys = self.track_keys_of(track);
            for k in &keys {
                lo = lo.min(number(k.v));
                hi = hi.max(number(k.v));
            }
            for pair in keys.windows(2) {
                let (v0, v1) = (number(pair[0].v), number(pair[1].v));
                if is_flat(v0, v1) {
                    flat |= pair[0].ease != Ease::Hold;
                } else if let Ease::Cubic([_, y1, _, y2]) = pair[0].ease {
                    for y in [y1, y2] {
                        let v = v0 + y * (v1 - v0);
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
            }
        }
        if lo > hi {
            (lo, hi) = (0.0, 1.0);
        }
        if hi - lo < 1e-6 * lo.abs().max(1.0) {
            let pad = (lo.abs() * 0.1).max(1.0);
            lo -= pad;
            hi += pad;
        }
        let top_pad = FIT_PAD + if flat { FLAT_BOX } else { 0.0 };
        let avail = (height - CURVES_RULER - FIT_PAD - top_pad).max(1.0);
        self.curves.ppv = (avail / (hi - lo)).clamp(MIN_PPV, MAX_PPV);
        self.curves.v_top = hi + top_pad / self.curves.ppv;
        self.curves.fitted = Some(shown.to_vec());
        self.timeline.dirty = true;
    }

    /// Ctrl/Cmd+wheel zooms time, Alt+wheel zooms values (both around the
    /// pointer), Shift+wheel pans time, the wheel pans values.
    pub fn curves_wheel(&mut self, dx: f32, dy: f32, p: Pointer) {
        self.fit_timeline();
        self.ensure_curves_fit();
        if p.ctrl {
            self.timeline_wheel(0.0, dy, true, p.x);
        } else if p.alt {
            let anchor = self.curves_value(p.y);
            self.curves.ppv = (self.curves.ppv * (-dy * 0.01).exp()).clamp(MIN_PPV, MAX_PPV);
            self.curves.v_top = anchor + (p.y - CURVES_RULER) / self.curves.ppv;
        } else if p.shift || dx.abs() > dy.abs() {
            let d = if dx != 0.0 { dx } else { dy };
            self.timeline_wheel(d, 0.0, false, p.x);
        } else {
            self.curves.v_top -= dy / self.curves.ppv;
        }
        self.timeline.dirty = true;
    }

    // ---- Geometry ----

    /// The segments of a shown track, in screen space.
    fn segments(&self, keys: &[Key]) -> Vec<Segment> {
        keys.windows(2)
            .map(|pair| {
                let (k0, k1) = (pair[0], pair[1]);
                let (v0, v1) = (number(k0.v), number(k1.v));
                let p0 = [self.timeline_x(k0.t), self.curves_y(v0)];
                let p3 = [self.timeline_x(k1.t), self.curves_y(v1)];
                let flat = is_flat(v0, v1);
                let cubic = match k0.ease {
                    Ease::Hold => None,
                    Ease::Linear => Some(LINEAR_AS_CUBIC),
                    Ease::Cubic(p) => Some(p),
                };
                let [x1, y1, x2, y2] = cubic.unwrap_or(LINEAR_AS_CUBIC);
                let (dt, dv) = (k1.t - k0.t, v1 - v0);
                let (h1, h2) = if flat {
                    let w = p3[0] - p0[0];
                    (
                        [p0[0] + x1 * w, p0[1] - y1 * FLAT_BOX],
                        [p0[0] + x2 * w, p0[1] - y2 * FLAT_BOX],
                    )
                } else {
                    (
                        [self.timeline_x(k0.t + x1 * dt), self.curves_y(v0 + y1 * dv)],
                        [self.timeline_x(k0.t + x2 * dt), self.curves_y(v0 + y2 * dv)],
                    )
                };
                let curved = matches!(k0.ease, Ease::Cubic(_)) && !flat;
                let (c1, c2) = if curved { (h1, h2) } else { (p0, p3) };
                Segment {
                    k0,
                    k1,
                    p0,
                    p3,
                    c1,
                    c2,
                    flat,
                    cubic,
                    h1,
                    h2,
                }
            })
            .collect()
    }

    /// Which handles of a segment show: those next to a selected key.
    fn ease_handles_shown(seg: &Segment, selected: &HashSet<KeyId>) -> [bool; 2] {
        // Hold has no handles, nor does a jump (two keys at one time).
        if seg.cubic.is_none() || seg.k1.t - seg.k0.t <= 1e-6 {
            return [false, false];
        }
        [selected.contains(&seg.k0.id), selected.contains(&seg.k1.id)]
    }

    /// The keys of the shown tracks.
    fn shown_key_ids(&self) -> HashSet<KeyId> {
        let (shown, _) = self.curve_tracks();
        shown
            .into_iter()
            .flat_map(|t| self.track_keys_of(t))
            .map(|k| k.id)
            .collect()
    }

    fn curves_hit(&self, pos: [f32; 2], alt: bool) -> Option<CurvesHit> {
        let selected: HashSet<KeyId> = self.editor.selection().keys.iter().copied().collect();
        let (shown, _) = self.curve_tracks();
        let mut key: Option<(f32, KeyId)> = None;
        let mut handle: Option<(f32, CurvesHit)> = None;
        let mut curve: Option<(f32, KeyId, KeyId)> = None;
        for track in shown {
            let keys = self.track_keys_of(track);
            for k in &keys {
                let d = distance(pos, [self.timeline_x(k.t), self.curves_y(number(k.v))]);
                if d <= HIT && key.as_ref().is_none_or(|b| d < b.0) {
                    key = Some((d, k.id));
                }
            }
            for seg in self.segments(&keys) {
                let shows = Self::ease_handles_shown(&seg, &selected);
                for (side, at, on) in [
                    (HandleSide::Out, seg.h1, shows[0]),
                    (HandleSide::In, seg.h2, shows[1]),
                ] {
                    let d = distance(pos, at);
                    if on && d <= HIT && handle.as_ref().is_none_or(|b| d < b.0) {
                        handle = Some((
                            d,
                            CurvesHit::Handle {
                                key: seg.k0.id,
                                side,
                                frame: seg.frame(),
                                ease: seg.cubic.expect("handles show on eased segments"),
                            },
                        ));
                    }
                }
                let points = seg.points();
                let d = points
                    .windows(2)
                    .map(|w| segment_distance(pos, w[0], w[1]))
                    .fold(f32::INFINITY, f32::min);
                if d <= CURVE_HIT && curve.as_ref().is_none_or(|b| d < b.0) {
                    curve = Some((d, seg.k0.id, seg.k1.id));
                }
            }
        }
        let key = key.map(|(_, id)| CurvesHit::Key(id));
        let handle = handle.map(|(_, h)| h);
        let curve = curve.map(|(_, a, b)| CurvesHit::Curve(a, b));
        if alt && handle.is_some() {
            return handle;
        }
        key.or(handle).or(curve)
    }

    fn set_key_selection(&mut self, keys: Vec<KeyId>) {
        let selection = Selection {
            keys,
            ..self.editor.selection().clone()
        };
        self.editor.select(selection);
        self.timeline.dirty = true;
    }

    // ---- Pointer ----

    /// A press on the curves canvas: scrub in the ruler, pan (middle button
    /// or Space), drag a handle, select and drag keys or a segment, or box
    /// select.
    pub fn curves_pointer_down(&mut self, p: Pointer) {
        self.end_gestures();
        self.fit_timeline();
        self.ensure_curves_fit();
        let pos = [p.x, p.y];
        if self.animation().is_none() {
            return;
        }
        if p.middle || self.space {
            self.curves.drag = Some(CurvesDrag::Pan { last: pos });
            return;
        }
        if pos[1] < CURVES_RULER {
            self.set_time(self.timeline_time(pos[0]));
            self.curves.drag = Some(CurvesDrag::Scrub);
            return;
        }
        let selected = self.editor.selection().keys.clone();
        let ids = match self.curves_hit(pos, p.alt) {
            Some(CurvesHit::Handle {
                key,
                side,
                frame,
                ease,
            }) => {
                self.curves.drag = Some(CurvesDrag::Pending {
                    start: pos,
                    then: Box::new(CurvesDrag::Handle {
                        key,
                        side,
                        frame,
                        ease,
                    }),
                    deselect: Vec::new(),
                });
                return;
            }
            Some(CurvesHit::Key(id)) => vec![id],
            Some(CurvesHit::Curve(a, b)) => vec![a, b],
            None => {
                let base = if p.shift { selected } else { Vec::new() };
                self.set_key_selection(base.clone());
                self.curves.drag = Some(CurvesDrag::Pending {
                    start: pos,
                    then: Box::new(CurvesDrag::Marquee {
                        start: pos,
                        current: pos,
                        base,
                    }),
                    deselect: Vec::new(),
                });
                return;
            }
        };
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
        self.set_key_selection(keys.clone());
        let shown = self.shown_key_ids();
        let ids = keys.into_iter().filter(|k| shown.contains(k)).collect();
        self.curves.drag = Some(CurvesDrag::Pending {
            start: pos,
            then: Box::new(CurvesDrag::Keys { start: pos, ids }),
            deselect,
        });
    }

    pub fn curves_pointer_move(&mut self, p: Pointer) {
        let pos = [p.x, p.y];
        let drag = match self.curves.drag.take() {
            None => return,
            Some(CurvesDrag::Pending {
                start,
                then,
                deselect,
            }) => {
                if distance(pos, start) < DRAG_THRESHOLD {
                    self.curves.drag = Some(CurvesDrag::Pending {
                        start,
                        then,
                        deselect,
                    });
                    return;
                }
                match *then {
                    CurvesDrag::Keys { .. } => self.editor.begin("Move keys"),
                    CurvesDrag::Handle { .. } => self.editor.begin("Edit curve"),
                    _ => {}
                }
                *then
            }
            Some(drag) => drag,
        };
        let drag = match drag {
            CurvesDrag::Scrub => {
                self.set_time(self.timeline_time(pos[0]));
                CurvesDrag::Scrub
            }
            CurvesDrag::Pan { last } => {
                self.timeline_wheel(last[0] - pos[0], 0.0, false, pos[0]);
                self.curves.v_top += (pos[1] - last[1]) / self.curves.ppv;
                CurvesDrag::Pan { last: pos }
            }
            CurvesDrag::Keys { start, ids } => {
                let (mut dx, mut dy) = (pos[0] - start[0], pos[1] - start[1]);
                if p.shift {
                    // Along the axis the pointer moved most.
                    if dx.abs() >= dy.abs() {
                        dy = 0.0;
                    } else {
                        dx = 0.0;
                    }
                }
                let dt = self.timeline_time(start[0] + dx) - self.timeline_time(start[0]);
                let dv = self.curves_value(start[1] + dy) - self.curves_value(start[1]);
                // A value-only drag leaves times as they are.
                let fps = (!p.ctrl && dx != 0.0).then(|| self.fps());
                let result = self.editor.update(|tx| tx.move_keys(&ids, dt, dv, fps));
                self.report(result);
                CurvesDrag::Keys { start, ids }
            }
            CurvesDrag::Handle {
                key,
                side,
                frame,
                ease,
            } => {
                let x = ((self.timeline_time(pos[0]) - frame.t0) / (frame.t1 - frame.t0))
                    .clamp(0.0, 1.0);
                let y = if frame.flat {
                    (frame.line_y - pos[1]) / FLAT_BOX
                } else {
                    (self.curves_value(pos[1]) - frame.v0) / (frame.v1 - frame.v0)
                };
                let mut e = ease;
                match side {
                    HandleSide::Out => (e[0], e[1]) = (x, y),
                    HandleSide::In => (e[2], e[3]) = (x, y),
                }
                let result = self.editor.update(|tx| tx.set_ease(&[key], Ease::Cubic(e)));
                self.report(result);
                CurvesDrag::Handle {
                    key,
                    side,
                    frame,
                    ease,
                }
            }
            CurvesDrag::Marquee { start, base, .. } => {
                let mut keys = base.clone();
                keys.extend(
                    self.curve_keys_in(start, pos)
                        .into_iter()
                        .filter(|k| !base.contains(k)),
                );
                self.set_key_selection(keys);
                CurvesDrag::Marquee {
                    start,
                    current: pos,
                    base,
                }
            }
            pending @ CurvesDrag::Pending { .. } => pending,
        };
        self.curves.drag = Some(drag);
        self.timeline.dirty = true;
    }

    pub fn curves_pointer_up(&mut self, p: Pointer) {
        if self.curves.drag.is_some() {
            self.curves_pointer_move(p);
        }
        self.finish_curves_drag();
    }

    /// Ends a curves drag (key and handle drags commit as one undo step).
    pub(crate) fn finish_curves_drag(&mut self) {
        match self.curves.drag.take() {
            Some(drag) if drag.is_gesture() => self.editor.commit(),
            Some(CurvesDrag::Pending { deselect, .. }) if !deselect.is_empty() => {
                let mut keys = self.editor.selection().keys.clone();
                keys.retain(|k| !deselect.contains(k));
                self.set_key_selection(keys);
            }
            _ => {}
        }
        self.timeline.dirty = true;
    }

    /// Cancels a curves drag: a key or handle drag is undone.
    pub(crate) fn cancel_curves_drag(&mut self) -> bool {
        match self.curves.drag.take() {
            Some(drag) => {
                if drag.is_gesture() {
                    self.editor.cancel();
                }
                self.timeline.dirty = true;
                true
            }
            None => false,
        }
    }

    /// Shown keys inside the rectangle between two points.
    fn curve_keys_in(&self, a: [f32; 2], b: [f32; 2]) -> Vec<KeyId> {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        let (shown, _) = self.curve_tracks();
        let mut out = Vec::new();
        for track in shown {
            for k in self.track_keys_of(track) {
                let (x, y) = (self.timeline_x(k.t), self.curves_y(number(k.v)));
                if x >= x0 && x <= x1 && y >= y0 && y <= y1 && !out.contains(&k.id) {
                    out.push(k.id);
                }
            }
        }
        out
    }

    /// A right-click on the curves: selects the key or segment under the
    /// pointer unless selected already. Returns whether to show the keys'
    /// menu.
    pub fn curves_context_menu(&mut self, p: Pointer) -> bool {
        self.cancel_curves_drag();
        self.end_gestures();
        self.fit_timeline();
        self.ensure_curves_fit();
        let ids = match self.curves_hit([p.x, p.y], false) {
            Some(CurvesHit::Key(id)) => vec![id],
            Some(CurvesHit::Curve(a, b)) => vec![a, b],
            _ => Vec::new(),
        };
        let selected = &self.editor.selection().keys;
        if !ids.is_empty() && !ids.iter().all(|k| selected.contains(k)) {
            self.set_key_selection(ids);
        }
        !self.editor.selection().keys.is_empty()
    }

    pub fn curves_cursor(&self, x: f32, y: f32) -> CursorHint {
        match &self.curves.drag {
            Some(CurvesDrag::Keys { .. }) => return CursorHint::Move,
            Some(CurvesDrag::Pan { .. } | CurvesDrag::Handle { .. }) => {
                return CursorHint::Grabbing;
            }
            _ => {}
        }
        if self.space {
            return CursorHint::Grab;
        }
        if y < CURVES_RULER || self.curves.ppv <= 0.0 {
            return CursorHint::Default;
        }
        match self.curves_hit([x, y], false) {
            Some(CurvesHit::Handle { .. }) => CursorHint::Grab,
            Some(_) => CursorHint::Move,
            None => CursorHint::Default,
        }
    }

    // ---- Display list ----

    /// The curves canvas's display list.
    pub fn curves_items(&mut self) -> Vec<TimelineItem> {
        self.fit_timeline();
        self.ensure_curves_fit();
        let [width, height] = self.curves.size;
        let mut items = vec![TimelineItem::Rect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
            role: TimelineRole::Background,
        }];
        if self.animation().is_none() || height <= CURVES_RULER {
            return items;
        }
        // Past the end.
        let end = crisp(self.timeline_x(self.duration()));
        if end < width {
            items.push(TimelineItem::Rect {
                x: end.max(0.0),
                y: CURVES_RULER,
                w: width - end.max(0.0),
                h: height - CURVES_RULER,
                role: TimelineRole::PastEnd,
            });
        }
        // Value grid and labels.
        let (step, decimals) = value_step(self.curves.ppv);
        let top = f64::from(self.curves.v_top);
        let bottom = f64::from(self.curves_value(height));
        let first = (bottom / step).floor() as i64;
        let last = (top / step).ceil() as i64;
        for i in first..=last {
            let v = i as f64 * step;
            let y = crisp(self.curves_y(v as f32));
            if y < CURVES_RULER || y > height {
                continue;
            }
            items.push(TimelineItem::Line {
                from: [0.0, y],
                to: [width, y],
                dashed: false,
                role: TimelineRole::Grid,
            });
            if y >= CURVES_RULER + 10.0 {
                items.push(TimelineItem::Text {
                    at: [4.0, y - 7.0],
                    text: value_label(v, decimals),
                    role: TimelineRole::Text,
                });
            }
        }

        let selected: HashSet<KeyId> = self.editor.selection().keys.iter().copied().collect();
        let (shown, _) = self.curve_tracks();
        let tracks: Vec<(CurveTrack, Vec<Key>, Vec<Segment>)> = shown
            .into_iter()
            .map(|t| {
                let keys = self.track_keys_of(t);
                let segments = self.segments(&keys);
                (t, keys, segments)
            })
            .collect();
        // Curves, held flat outside the keys.
        for (track, keys, segments) in &tracks {
            let role = track.role();
            let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
                continue;
            };
            let y0 = self.curves_y(number(first.v));
            let x0 = self.timeline_x(first.t);
            if x0 > 0.0 {
                items.push(line_curve([0.0, y0], [x0, y0], true, 1.0, role));
            }
            let y1 = self.curves_y(number(last.v));
            let x1 = self.timeline_x(last.t);
            if x1 < width {
                items.push(line_curve([x1, y1], [width, y1], true, 1.0, role));
            }
            for seg in segments {
                if seg.cubic.is_none() {
                    let corner = [seg.p3[0], seg.p0[1]];
                    items.push(line_curve(seg.p0, corner, false, 1.5, role));
                    items.push(line_curve(corner, seg.p3, true, 1.0, role));
                } else {
                    items.push(TimelineItem::Curve {
                        from: seg.p0,
                        c1: seg.c1,
                        c2: seg.c2,
                        to: seg.p3,
                        dashed: false,
                        width: 1.5,
                        role,
                    });
                }
            }
        }
        // Flat boxes and handles of segments next to selected keys.
        for (_, _, segments) in &tracks {
            for seg in segments {
                let shows = Self::ease_handles_shown(seg, &selected);
                if shows == [false, false] {
                    continue;
                }
                if seg.flat {
                    let top = seg.p0[1] - FLAT_BOX;
                    items.push(TimelineItem::Rect {
                        x: seg.p0[0],
                        y: top,
                        w: seg.p3[0] - seg.p0[0],
                        h: FLAT_BOX,
                        role: TimelineRole::FlatBox,
                    });
                    items.push(TimelineItem::Curve {
                        from: seg.p0,
                        c1: seg.h1,
                        c2: seg.h2,
                        to: [seg.p3[0], top],
                        dashed: true,
                        width: 1.0,
                        role: TimelineRole::Handle,
                    });
                }
                let ends = [(seg.p0, seg.h1), (seg.p3, seg.h2)];
                let box_end = [seg.p3[0], seg.p0[1] - FLAT_BOX];
                for (i, (key_at, at)) in ends.into_iter().enumerate() {
                    if !shows[i] {
                        continue;
                    }
                    // In the flat box the in handle hangs from its top-right
                    // corner (ease value 1).
                    let from = if seg.flat && i == 1 { box_end } else { key_at };
                    items.push(line_curve(from, at, false, 1.0, TimelineRole::Handle));
                    items.push(TimelineItem::Handle {
                        at,
                        role: TimelineRole::Handle,
                    });
                }
            }
        }
        // Keys on top, selected ones last (curves often share a key's
        // place).
        for pass_selected in [false, true] {
            for (_, keys, _) in &tracks {
                for k in keys
                    .iter()
                    .filter(|k| selected.contains(&k.id) == pass_selected)
                {
                    let at = [self.timeline_x(k.t), self.curves_y(number(k.v))];
                    if at[0] < -KEY_SIZE || at[0] > width + KEY_SIZE {
                        continue;
                    }
                    items.push(TimelineItem::Key {
                        at,
                        shape: KeyShape::of(k.ease),
                        size: KEY_SIZE,
                        role: if pass_selected {
                            TimelineRole::KeySelected
                        } else {
                            TimelineRole::Key
                        },
                    });
                }
            }
        }
        self.push_time_ruler(&mut items, width, height);
        if let Some(CurvesDrag::Marquee { start, current, .. }) = &self.curves.drag {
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
}

fn line_curve(
    from: [f32; 2],
    to: [f32; 2],
    dashed: bool,
    width: f32,
    role: TimelineRole,
) -> TimelineItem {
    TimelineItem::Curve {
        from,
        c1: from,
        c2: to,
        to,
        dashed,
        width,
        role,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_steps_keep_labels_apart() {
        assert_eq!(value_step(3.0), (10.0, 0));
        assert_eq!(value_step(30.0), (1.0, 0));
        assert_eq!(value_step(100.0), (0.5, 1));
        assert_eq!(value_step(400.0), (0.1, 1));
        assert_eq!(value_step(0.2), (200.0, 0));
        assert_eq!(value_label(-0.0, 1), "0.0");
        assert_eq!(value_label(-0.5, 1), "-0.5");
    }

    #[test]
    fn cubic_points_hit_the_ends() {
        let (a, b) = ([0.0, 0.0], [10.0, 5.0]);
        assert_eq!(cubic_point(a, a, b, b, 0.0), a);
        assert_eq!(cubic_point(a, a, b, b, 1.0), b);
        assert!((segment_distance([5.0, 5.0], [0.0, 0.0], [10.0, 0.0]) - 5.0).abs() < 1e-6);
    }
}
