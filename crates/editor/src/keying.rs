//! Animate mode (`docs/design/phase-2-editor.md` §1.4 and the milestone 6
//! plan): edits to animatable properties become keys at the playhead, other
//! edits are refused, and what the canvas shows is the animation sampled
//! with the runtime's own `Track::sample`.

use std::collections::HashSet;

use animate_core::{self as core, CubicBezier, NodeProp};

use crate::{
    editor::{EditError, Tx, invalid},
    model::*,
};

type Result<T, E = EditError> = std::result::Result<T, E>;

/// Two keys closer than this in time are the same key.
pub const SAME_TIME: f32 = 1e-6;

/// What edits do: change base values (Design), or key the animation at the
/// playhead (Animate). Editor state, not undoable.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum EditMode {
    #[default]
    Design,
    /// `animation` is `None` when the active artboard has none: canvas edits
    /// are refused until one is created.
    Animate {
        animation: Option<AnimationKey>,
        /// Seconds.
        time: f32,
    },
}

impl EditMode {
    pub fn is_animate(self) -> bool {
        matches!(self, Self::Animate { .. })
    }
}

impl PropPath {
    fn node_prop(self) -> Option<NodeProp> {
        Some(match self {
            Self::X => NodeProp::X,
            Self::Y => NodeProp::Y,
            Self::Rotation => NodeProp::Rotation,
            Self::ScaleX => NodeProp::ScaleX,
            Self::ScaleY => NodeProp::ScaleY,
            Self::OriginX => NodeProp::OriginX,
            Self::OriginY => NodeProp::OriginY,
            Self::Opacity => NodeProp::Opacity,
            _ => return None,
        })
    }

    /// A short label for the timeline ("X", "Fill 1 color", "Stop 2 offset").
    pub fn label(self) -> String {
        let paint = |p: PaintRef| match p {
            PaintRef::Fill(i) => format!("Fill {}", i + 1),
            PaintRef::Stroke(i) => format!("Stroke {}", i + 1),
        };
        match self {
            Self::X => "X".into(),
            Self::Y => "Y".into(),
            Self::Rotation => "Rotation".into(),
            Self::ScaleX => "Scale X".into(),
            Self::ScaleY => "Scale Y".into(),
            Self::OriginX => "Origin X".into(),
            Self::OriginY => "Origin Y".into(),
            Self::Opacity => "Opacity".into(),
            Self::Color(p) => format!("{} color", paint(p)),
            Self::StrokeWidth(i) => format!("Stroke {} width", i + 1),
            Self::StopColor(p, s) => format!("{} stop {} color", paint(p), s + 1),
            Self::StopOffset(p, s) => format!("{} stop {} offset", paint(p), s + 1),
        }
    }
}

fn paint_of(data: &NodeData, p: PaintRef) -> Option<&Paint> {
    match p {
        PaintRef::Fill(i) => data.fills.get(i as usize),
        PaintRef::Stroke(i) => data.strokes.get(i as usize),
    }
}

fn paint_of_mut(data: &mut NodeData, p: PaintRef) -> Option<&mut Paint> {
    match p {
        PaintRef::Fill(i) => data.fills.get_mut(i as usize),
        PaintRef::Stroke(i) => data.strokes.get_mut(i as usize),
    }
}

fn stops_mut(kind: &mut PaintKind) -> Option<&mut Vec<Stop>> {
    match kind {
        PaintKind::Solid(_) => None,
        PaintKind::Linear { stops, .. } | PaintKind::Radial { stops, .. } => Some(stops),
    }
}

fn transform_field(t: &mut Transform, prop: NodeProp) -> &mut f32 {
    match prop {
        NodeProp::X => &mut t.x,
        NodeProp::Y => &mut t.y,
        NodeProp::Rotation => &mut t.rotation,
        NodeProp::ScaleX => &mut t.scale_x,
        NodeProp::ScaleY => &mut t.scale_y,
        NodeProp::OriginX => &mut t.origin_x,
        NodeProp::OriginY => &mut t.origin_y,
        NodeProp::Opacity => unreachable!("opacity is not a transform field"),
    }
}

/// The value of an animatable property of `data`, if the node has it.
pub fn prop_value(data: &NodeData, prop: PropPath) -> Option<KeyValue> {
    use KeyValue::{Color, Number};
    let t = &data.transform;
    Some(match prop {
        PropPath::X => Number(t.x),
        PropPath::Y => Number(t.y),
        PropPath::Rotation => Number(t.rotation),
        PropPath::ScaleX => Number(t.scale_x),
        PropPath::ScaleY => Number(t.scale_y),
        PropPath::OriginX => Number(t.origin_x),
        PropPath::OriginY => Number(t.origin_y),
        PropPath::Opacity => Number(data.opacity),
        PropPath::Color(p) => match paint_of(data, p)?.kind {
            PaintKind::Solid(c) => Color(c),
            _ => return None,
        },
        PropPath::StrokeWidth(i) => Number(data.strokes.get(i as usize)?.stroke?.width),
        PropPath::StopColor(p, s) => Color(paint_of(data, p)?.kind.stops().get(s as usize)?.color),
        PropPath::StopOffset(p, s) => {
            Number(paint_of(data, p)?.kind.stops().get(s as usize)?.offset)
        }
    })
}

/// Sets an animatable property of `data`. False when the node lacks it or
/// the value has the wrong kind.
pub fn set_prop_value(data: &mut NodeData, prop: PropPath, v: KeyValue) -> bool {
    match (prop_slot(data, prop), v) {
        (Some(Slot::Number(n)), KeyValue::Number(v)) => *n = v,
        (Some(Slot::Color(c)), KeyValue::Color(v)) => *c = v,
        _ => return false,
    }
    true
}

enum Slot<'a> {
    Number(&'a mut f32),
    Color(&'a mut Rgba8),
}

fn prop_slot(data: &mut NodeData, prop: PropPath) -> Option<Slot<'_>> {
    match prop {
        PropPath::Opacity => Some(Slot::Number(&mut data.opacity)),
        PropPath::Color(p) => match &mut paint_of_mut(data, p)?.kind {
            PaintKind::Solid(c) => Some(Slot::Color(c)),
            _ => None,
        },
        PropPath::StrokeWidth(i) => data
            .strokes
            .get_mut(i as usize)?
            .stroke
            .as_mut()
            .map(|s| Slot::Number(&mut s.width)),
        PropPath::StopColor(p, s) => {
            let stop = stops_mut(&mut paint_of_mut(data, p)?.kind)?.get_mut(s as usize)?;
            Some(Slot::Color(&mut stop.color))
        }
        PropPath::StopOffset(p, s) => {
            let stop = stops_mut(&mut paint_of_mut(data, p)?.kind)?.get_mut(s as usize)?;
            Some(Slot::Number(&mut stop.offset))
        }
        _ => {
            let field = prop.node_prop().expect("transform property");
            Some(Slot::Number(transform_field(&mut data.transform, field)))
        }
    }
}

/// Every property of `data` that keys can animate, in inspector order.
pub fn animatable_props(data: &NodeData) -> Vec<PropPath> {
    let mut out = vec![
        PropPath::X,
        PropPath::Y,
        PropPath::Rotation,
        PropPath::ScaleX,
        PropPath::ScaleY,
        PropPath::OriginX,
        PropPath::OriginY,
        PropPath::Opacity,
    ];
    let lists = [(&data.fills, true), (&data.strokes, false)];
    for (paints, fill) in lists {
        for (i, paint) in paints.iter().enumerate() {
            let p = if fill {
                PaintRef::Fill(i as u32)
            } else {
                PaintRef::Stroke(i as u32)
            };
            match &paint.kind {
                PaintKind::Solid(_) => out.push(PropPath::Color(p)),
                kind => {
                    for s in 0..kind.stops().len() as u32 {
                        out.push(PropPath::StopColor(p, s));
                        out.push(PropPath::StopOffset(p, s));
                    }
                }
            }
            if !fill {
                out.push(PropPath::StrokeWidth(i as u32));
            }
        }
    }
    out
}

/// A track's value at `time`, sampled by the runtime's code.
pub fn sample(keys: &[Key], time: f32) -> Option<KeyValue> {
    let first = keys.first()?;
    let mut curves = Vec::new();
    let eases = keys
        .iter()
        .map(|k| match k.ease {
            Ease::Linear => core::Ease::Linear,
            Ease::Hold => core::Ease::Hold,
            Ease::Cubic([x1, y1, x2, y2]) => {
                curves.push(CubicBezier::new(x1, y1, x2, y2));
                core::Ease::Cubic(curves.len() as u32 - 1)
            }
        })
        .collect();
    let values = match first.v {
        KeyValue::Number(_) => core::TrackValues::Number(
            keys.iter()
                .map(|k| match k.v {
                    KeyValue::Number(n) => n,
                    KeyValue::Color(_) => 0.0,
                })
                .collect(),
        ),
        KeyValue::Color(_) => core::TrackValues::Color(
            keys.iter()
                .map(|k| match k.v {
                    KeyValue::Color(c) => c.to_color(),
                    KeyValue::Number(_) => core::Color::rgba(0.0, 0.0, 0.0, 0.0),
                })
                .collect(),
        ),
    };
    let track = core::Track {
        target: core::Target::PaintColor(0),
        times: keys.iter().map(|k| k.t).collect(),
        values,
        eases,
    };
    Some(match track.sample(time, &mut 0, &curves) {
        core::Value::Number(n) => KeyValue::Number(n),
        core::Value::Color(c) => KeyValue::Color(Rgba8::from_color(c)),
    })
}

impl Document {
    /// A node's data as shown at `time` of `animation`: base values with the
    /// animation's tracks sampled. Base data when the animation is not the
    /// node's artboard's.
    pub fn shown_data(
        &self,
        node: NodeKey,
        animation: Option<AnimationKey>,
        time: f32,
    ) -> NodeData {
        let n = &self.nodes[node];
        let mut data = n.data.clone();
        let Some(anim) = animation
            .filter(|&a| self.is_live_animation(a))
            .map(|a| &self.animations[a])
            .filter(|a| a.artboard == n.artboard)
        else {
            return data;
        };
        for track in anim.tracks.iter().filter(|t| t.node == node) {
            if let Some(v) = sample(&track.keys, time) {
                set_prop_value(&mut data, track.prop, v);
            }
        }
        data
    }

    /// The node's data as the current mode shows it.
    pub fn shown_in(&self, node: NodeKey, mode: EditMode) -> NodeData {
        match mode {
            EditMode::Design => self.nodes[node].data.clone(),
            EditMode::Animate { animation, time } => self.shown_data(node, animation, time),
        }
    }

    /// The keys of a track, if the animation has it.
    pub fn track_keys(
        &self,
        animation: AnimationKey,
        node: NodeKey,
        prop: PropPath,
    ) -> Option<&[Key]> {
        self.animations
            .get(animation)?
            .tracks
            .iter()
            .find(|t| t.node == node && t.prop == prop)
            .map(|t| t.keys.as_slice())
    }
}

/// `data` with everything keys can change, and the fields Animate mode may
/// change on the base, set to fixed values: what must stay equal.
fn fixed_part(data: &NodeData) -> NodeData {
    let mut out = data.clone();
    for prop in animatable_props(data) {
        let v = if prop.is_color() {
            KeyValue::Color(Rgba8::BLACK)
        } else {
            KeyValue::Number(0.0)
        };
        set_prop_value(&mut out, prop, v);
    }
    out.name = None;
    out.hidden = false;
    out.locked = false;
    out
}

/// Why a change of non-animatable fields is refused.
fn not_animatable(old: &NodeData, new: &NodeData) -> String {
    let what = if old.geometry != new.geometry {
        if std::mem::discriminant(&old.geometry) == std::mem::discriminant(&new.geometry)
            && matches!(old.geometry, Geometry::Path { .. })
        {
            "Path points aren't"
        } else {
            "Size and shape aren't"
        }
    } else if old.clip != new.clip {
        "Clipping isn't"
    } else if old.id != new.id {
        "IDs aren't"
    } else if old.fills.len() != new.fills.len() || old.strokes.len() != new.strokes.len() {
        "Adding or removing paints isn't"
    } else {
        "Paint types, gradient points and stroke styles aren't"
    };
    format!("{what} animatable. Switch to Design mode to change them.")
}

impl Tx<'_> {
    pub fn mode(&self) -> EditMode {
        self.mode
    }

    /// A node's data as the edit's mode shows it.
    pub fn shown(&self, node: NodeKey) -> Result<NodeData> {
        self.live_node(node)?;
        Ok(self.doc.shown_in(node, self.mode))
    }

    /// Refuses edits that only Design mode allows.
    pub(crate) fn design_only(&self, what: &str) -> Result<()> {
        if self.mode.is_animate() {
            invalid(format!("Switch to Design mode to {what}."))
        } else {
            Ok(())
        }
    }

    /// Animate mode's `set_node`: changed animatable properties become keys
    /// at the playhead; name, hidden and locked change the base; anything
    /// else is refused.
    pub(crate) fn set_node_keyed(
        &mut self,
        animation: Option<AnimationKey>,
        time: f32,
        node: NodeKey,
        data: NodeData,
    ) -> Result<()> {
        let current = self.live_node(node)?.data.clone();
        let shown = self.doc.shown_data(node, animation, time);
        if fixed_part(&data) != fixed_part(&shown) {
            return invalid(not_animatable(&shown, &data));
        }
        let mut base = current.clone();
        base.name = data.name.clone();
        base.hidden = data.hidden;
        base.locked = data.locked;
        if base != current {
            self.set_node_base(node, base)?;
        }
        let changed: Vec<(PropPath, KeyValue)> = animatable_props(&data)
            .into_iter()
            .filter_map(|p| {
                let v = prop_value(&data, p)?;
                (prop_value(&shown, p) != Some(v)).then_some((p, v))
            })
            .collect();
        if changed.is_empty() {
            return Ok(());
        }
        let Some(animation) = animation else {
            return invalid("Create an animation first.");
        };
        if self.doc.animations[animation].artboard != self.doc.nodes[node].artboard {
            return invalid("This layer is in another artboard than the animation.");
        }
        for (prop, v) in changed {
            if self.doc.track_keys(animation, node, prop).is_none() && time > SAME_TIME {
                // A new track starts from the value shown before the edit,
                // so the change animates.
                let before = prop_value(&shown, prop).expect("the node has it");
                self.key_at(animation, node, prop, 0.0, before)?;
            }
            self.key_at(animation, node, prop, time, v)?;
        }
        Ok(())
    }

    /// Sets the key at `t` (keeping its ease and ID) or adds a linear one,
    /// creating the track if needed.
    pub fn key_at(
        &mut self,
        animation: AnimationKey,
        node: NodeKey,
        prop: PropPath,
        t: f32,
        v: KeyValue,
    ) -> Result<KeyId> {
        let ease = self
            .doc
            .track_keys(animation, node, prop)
            .and_then(|keys| keys.iter().find(|k| (k.t - t).abs() < SAME_TIME))
            .map_or(Ease::Linear, |k| k.ease);
        self.set_key(animation, node, prop, t, v, ease)
    }

    /// Adds a key with the shown value at the playhead, or removes the key
    /// there. Returns the new key, if one was added.
    pub fn toggle_key(&mut self, node: NodeKey, prop: PropPath) -> Result<Option<KeyId>> {
        let EditMode::Animate {
            animation: Some(animation),
            time,
        } = self.mode
        else {
            return invalid("Keys are added in Animate mode.");
        };
        let shown = self.shown(node)?;
        let Some(v) = prop_value(&shown, prop) else {
            return invalid("The layer has no such property.");
        };
        let existing = self
            .doc
            .track_keys(animation, node, prop)
            .and_then(|keys| keys.iter().find(|k| (k.t - time).abs() < SAME_TIME))
            .map(|k| k.id);
        match existing {
            Some(id) => {
                self.delete_keys(&[id])?;
                Ok(None)
            }
            None => self.key_at(animation, node, prop, time, v).map(Some),
        }
    }

    /// Sets the ease of the segments that start at the given keys.
    pub fn set_ease(&mut self, ids: &[KeyId], ease: Ease) -> Result<()> {
        let ids: HashSet<KeyId> = ids.iter().copied().collect();
        let edits = self.edited_tracks(&ids, |k| k.ease = ease);
        for (animation, node, prop, keys) in edits {
            self.set_track(animation, node, prop, Some(keys))?;
        }
        Ok(())
    }

    /// Moves keys by `delta` seconds (not below 0), each landing on a frame
    /// of `fps` when given, and adds `dv` to their values (number keys
    /// only: a value change of a color key is refused). A moved key replaces
    /// an unmoved key of its track at the time it lands on.
    pub fn move_keys(
        &mut self,
        ids: &[KeyId],
        delta: f32,
        dv: f32,
        fps: Option<f32>,
    ) -> Result<()> {
        if !delta.is_finite() {
            return invalid("key time is out of range");
        }
        if !dv.is_finite() {
            return invalid("value must be a number");
        }
        let ids: HashSet<KeyId> = ids.iter().copied().collect();
        let land = |t: f32| {
            let t = (t + delta).max(0.0);
            match fps {
                Some(fps) => (t * fps).round() / fps,
                None => t,
            }
        };
        let mut color = false;
        let edits = self.edited_tracks(&ids, |k| {
            k.t = land(k.t);
            match &mut k.v {
                KeyValue::Number(v) => *v += dv,
                KeyValue::Color(_) => color = true,
            }
        });
        if color && dv != 0.0 {
            return invalid("Color keys have no value to drag.");
        }
        for (animation, node, prop, mut keys) in edits {
            let landed: Vec<f32> = keys
                .iter()
                .filter(|k| ids.contains(&k.id))
                .map(|k| k.t)
                .collect();
            keys.retain(|k| {
                ids.contains(&k.id) || !landed.iter().any(|&t| (t - k.t).abs() < SAME_TIME)
            });
            keys.sort_by(|a, b| a.t.total_cmp(&b.t));
            self.set_track(animation, node, prop, Some(keys))?;
        }
        Ok(())
    }

    /// Sets the value of keys (the key panel). A value of the wrong kind for
    /// a track (a number for a color, or the reverse) is refused.
    pub fn set_key_value(&mut self, ids: &[KeyId], v: KeyValue) -> Result<()> {
        let ids: HashSet<KeyId> = ids.iter().copied().collect();
        let edits = self.edited_tracks(&ids, |k| k.v = v);
        for (animation, node, prop, keys) in edits {
            self.set_track(animation, node, prop, Some(keys))?;
        }
        Ok(())
    }

    /// Moves keys that share a time to `t` (the key panel's frame field),
    /// on a frame of `fps` when given. Keys at different times are refused.
    pub fn set_keys_time(&mut self, ids: &[KeyId], t: f32, fps: Option<f32>) -> Result<()> {
        let wanted: HashSet<KeyId> = ids.iter().copied().collect();
        let times: Vec<f32> = self
            .edited_tracks(&wanted, |_| {})
            .into_iter()
            .flat_map(|(_, _, _, keys)| keys)
            .filter(|k| wanted.contains(&k.id))
            .map(|k| k.t)
            .collect();
        let Some(&first) = times.first() else {
            return invalid("no such key");
        };
        if times.iter().any(|&t| (t - first).abs() >= SAME_TIME) {
            return invalid("The keys are at different times.");
        }
        if !t.is_finite() || t < 0.0 {
            return invalid("key time is out of range");
        }
        self.move_keys(ids, t - first, 0.0, fps)
    }

    /// Every track holding one of `ids`, with `f` applied to those keys.
    pub(crate) fn edited_tracks(
        &self,
        ids: &HashSet<KeyId>,
        mut f: impl FnMut(&mut Key),
    ) -> Vec<(AnimationKey, NodeKey, PropPath, Vec<Key>)> {
        let mut out = Vec::new();
        for (_, artboard) in self.doc.artboards() {
            for &animation in &artboard.animations {
                for track in &self.doc.animations[animation].tracks {
                    if track.keys.iter().any(|k| ids.contains(&k.id)) {
                        let mut keys = track.keys.clone();
                        for k in keys.iter_mut().filter(|k| ids.contains(&k.id)) {
                            f(k);
                        }
                        out.push((animation, track.node, track.prop, keys));
                    }
                }
            }
        }
        out
    }
}
