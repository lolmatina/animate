//! The document as the runtime sees it: one `animate_core` template and
//! instance per artboard, so the editor previews with the runtime's own
//! evaluation and rendering (`docs/design/phase-2-editor.md` §1.2).
//!
//! Structural changes rebuild the template through the same path as export
//! (document → file types → `animate_core::load`), so the loader validates
//! every edit. Value and geometry changes patch the template in place.

use std::{collections::HashMap, rc::Rc};

use animate_core::{self as core, GradientStop, Instance, LoadError, NodeId, NodeProp, StopRange};

use crate::{changes::ChangeSet, io, model::*};

/// One artboard's runtime template and instance.
pub struct Projection {
    artboard: ArtboardKey,
    instance: Instance,
    /// Node keys by `NodeId` index (hidden nodes are left out).
    order: Vec<NodeKey>,
    index: HashMap<NodeKey, NodeId>,
    animation: Option<AnimationKey>,
    time: f32,
    /// Bumped on every rebuild.
    revision: u64,
    /// Nodes whose geometry was patched since the last
    /// [`Projection::take_geometry_changes`].
    geometry_changes: Vec<NodeId>,
}

/// What [`Projection::sync`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    Unchanged,
    Patched,
    Rebuilt,
}

impl Projection {
    /// Builds the projection of an attached artboard, showing `animation`
    /// at `time` (or the base values for `None`).
    pub fn build(
        doc: &Document,
        artboard: ArtboardKey,
        animation: Option<AnimationKey>,
        time: f32,
    ) -> Result<Self, LoadError> {
        let (instance, order) = build_instance(doc, artboard)?;
        let mut projection = Self {
            artboard,
            index: index_of(&order),
            order,
            instance,
            animation,
            time,
            revision: 0,
            geometry_changes: Vec::new(),
        };
        projection.show(doc);
        Ok(projection)
    }

    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    pub fn template(&self) -> &Rc<core::Artboard> {
        self.instance.artboard()
    }

    pub fn artboard(&self) -> ArtboardKey {
        self.artboard
    }

    /// Changes on every rebuild; a renderer rebuilds its scene when it does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn node_id(&self, key: NodeKey) -> Option<NodeId> {
        self.index.get(&key).copied()
    }

    pub fn node_key(&self, id: NodeId) -> Option<NodeKey> {
        self.order.get(id.index()).copied()
    }

    pub fn animation(&self) -> Option<AnimationKey> {
        self.animation
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    /// Nodes whose path must be rebuilt by a renderer, since the last call.
    pub fn take_geometry_changes(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.geometry_changes)
    }

    /// Shows `animation` (or the base values for `None`) at `time`.
    pub fn set_animation(&mut self, doc: &Document, animation: Option<AnimationKey>, time: f32) {
        self.animation = animation;
        self.time = time;
        self.show(doc);
    }

    /// Moves to `time` within the current animation.
    pub fn seek(&mut self, time: f32) {
        self.time = time;
        self.instance.seek(time);
    }

    /// Starts playback of the shown animation from the current time.
    pub fn play(&mut self) {
        self.instance.play();
    }

    pub fn pause(&mut self) {
        self.instance.pause();
    }

    pub fn is_playing(&self) -> bool {
        self.instance.is_playing()
    }

    /// Advances playback (the runtime's own `advance`, with its loop modes).
    pub fn advance(&mut self, dt: f32) -> Option<core::PlaybackEvent> {
        let event = self.instance.advance(dt);
        self.time = self.instance.time();
        event
    }

    /// Brings the projection up to date with `changes`.
    pub fn sync(&mut self, doc: &Document, changes: &ChangeSet) -> Result<Update, LoadError> {
        let animations_changed = changes.animations.iter().any(|&a| {
            doc.animations
                .get(a)
                .is_some_and(|a| a.artboard == self.artboard)
        });
        if self.needs_rebuild(doc, changes) || (animations_changed && !self.patch_animations(doc)) {
            let (instance, order) = build_instance(doc, self.artboard)?;
            self.instance = instance;
            self.index = index_of(&order);
            self.order = order;
            self.revision += 1;
            self.geometry_changes.clear();
            self.show(doc);
            return Ok(Update::Rebuilt);
        }

        let mut patched = animations_changed;
        for &key in &changes.values {
            let Some(&id) = self.index.get(&key) else {
                continue;
            };
            let data = &doc.nodes[key].data;
            let template = self.instance.artboard_mut();
            patch_values(template, id, data);
            if changes.geometry.contains(&key) {
                template.nodes.shape[id.index()] = shape(&data.geometry);
                self.geometry_changes.push(id);
            }
            patched = true;
        }
        if !patched {
            return Ok(Update::Unchanged);
        }
        if animations_changed {
            // Re-applies the animation (whose duration may have changed) at
            // the projection's time.
            self.show(doc);
        } else {
            self.instance.refresh();
        }
        Ok(Update::Patched)
    }

    /// Writes the document's animations into the template when every
    /// animation still has the same tracks (targets, in order): keys, eases
    /// and animation data change in place, and the curve table is rebuilt
    /// as the loader builds it. False when a rebuild is needed (tracks added
    /// or removed, animations added or removed, or a track the loader would
    /// refuse).
    fn patch_animations(&mut self, doc: &Document) -> bool {
        let list = &doc.artboards[self.artboard].animations;
        let projected = |a: AnimationKey| {
            doc.animations[a]
                .tracks
                .iter()
                .filter(|t| self.index.contains_key(&t.node))
        };
        let template = self.instance.artboard();
        if list.len() != template.animations.len() {
            return false;
        }
        for (&a, compiled) in list.iter().zip(&template.animations) {
            if projected(a).count() != compiled.tracks.len() {
                return false;
            }
            for (track, c) in projected(a).zip(&compiled.tracks) {
                let id = self.index[&track.node];
                if target_of(template, id, track.prop) != Some(c.target)
                    || track
                        .keys
                        .iter()
                        .any(|k| matches!(k.v, KeyValue::Color(_)) != track.prop.is_color())
                {
                    return false;
                }
            }
        }

        let tracks: Vec<Vec<&Track>> = list.iter().map(|&a| projected(a).collect()).collect();
        let core::Artboard {
            animations, curves, ..
        } = self.instance.artboard_mut();
        curves.clear();
        for ((&a, compiled), tracks) in list.iter().zip(animations.iter_mut()).zip(tracks) {
            let data = &doc.animations[a].data;
            compiled.id.clone_from(&data.id);
            compiled.name.clone_from(&data.name);
            compiled.duration = data.duration;
            compiled.loop_mode = data.loop_mode;
            for (track, c) in tracks.into_iter().zip(&mut compiled.tracks) {
                c.times = track.keys.iter().map(|k| k.t).collect();
                c.values = if track.prop.is_color() {
                    core::TrackValues::Color(
                        track
                            .keys
                            .iter()
                            .map(|k| match k.v {
                                KeyValue::Color(c) => c.to_color(),
                                KeyValue::Number(_) => unreachable!("checked above"),
                            })
                            .collect(),
                    )
                } else {
                    core::TrackValues::Number(
                        track
                            .keys
                            .iter()
                            .map(|k| match k.v {
                                KeyValue::Number(n) => n,
                                KeyValue::Color(_) => unreachable!("checked above"),
                            })
                            .collect(),
                    )
                };
                c.eases = track
                    .keys
                    .iter()
                    .map(|k| match k.ease {
                        Ease::Linear => core::Ease::Linear,
                        Ease::Hold => core::Ease::Hold,
                        // Deduplicated in key order, as the loader does.
                        Ease::Cubic(p @ [x1, y1, x2, y2]) => {
                            let index = curves
                                .iter()
                                .position(|c| c.control_points() == p)
                                .unwrap_or_else(|| {
                                    curves.push(core::CubicBezier::new(x1, y1, x2, y2));
                                    curves.len() - 1
                                });
                            core::Ease::Cubic(index as u32)
                        }
                    })
                    .collect();
            }
        }
        true
    }

    fn needs_rebuild(&self, doc: &Document, changes: &ChangeSet) -> bool {
        if changes.structure.contains(&self.artboard) {
            return true;
        }
        if changes.artboards.contains(&self.artboard) {
            let data = &doc.artboards[self.artboard].data;
            let t = self.template();
            if t.id != data.id
                || t.name != data.name
                || t.width != data.width
                || t.height != data.height
                || t.background != data.background.map(Rgba8::to_color)
            {
                return true;
            }
        }
        false
    }

    /// Applies the animation and time to a fresh or updated instance. An
    /// animation that is no longer part of the artboard shows base values.
    fn show(&mut self, doc: &Document) {
        let index = self.animation.and_then(|a| {
            doc.artboards[self.artboard]
                .animations
                .iter()
                .position(|&k| k == a)
        });
        if index.is_none() {
            self.animation = None;
        }
        self.instance.set_animation(index.unwrap_or(usize::MAX));
        self.instance.seek(self.time);
    }
}

/// What a track of `prop` on node `id` animates in the template, resolved
/// as the loader resolves property paths. `None` where the loader refuses.
fn target_of(template: &core::Artboard, id: NodeId, prop: PropPath) -> Option<core::Target> {
    use core::Target;
    let node = |p| Some(Target::Node(id, p));
    let range = template.nodes.paints[id.index()];
    let slot = |p: PaintRef| match p {
        PaintRef::Fill(i) => range.fills().nth(i as usize),
        PaintRef::Stroke(i) => range.strokes().nth(i as usize),
    };
    let stops = |p: PaintRef| match template.paints[slot(p)?].kind {
        core::PaintKind::Solid(_) => None,
        core::PaintKind::Linear { stops, .. } | core::PaintKind::Radial { stops, .. } => {
            Some(stops)
        }
    };
    let stop = |p: PaintRef, s: u32| {
        let stops = stops(p)?;
        (s < stops.len).then_some(stops.start + s)
    };
    match prop {
        PropPath::X => node(NodeProp::X),
        PropPath::Y => node(NodeProp::Y),
        PropPath::Rotation => node(NodeProp::Rotation),
        PropPath::ScaleX => node(NodeProp::ScaleX),
        PropPath::ScaleY => node(NodeProp::ScaleY),
        PropPath::OriginX => node(NodeProp::OriginX),
        PropPath::OriginY => node(NodeProp::OriginY),
        PropPath::Opacity => node(NodeProp::Opacity),
        PropPath::Color(p) => {
            let slot = slot(p)?;
            matches!(template.paints[slot].kind, core::PaintKind::Solid(_))
                .then_some(Target::PaintColor(slot as u32))
        }
        PropPath::StrokeWidth(i) => Some(Target::StrokeWidth(slot(PaintRef::Stroke(i))? as u32)),
        PropPath::StopColor(p, s) => Some(Target::StopColor(stop(p, s)?)),
        PropPath::StopOffset(p, s) => Some(Target::StopOffset(stop(p, s)?)),
    }
}

fn build_instance(
    doc: &Document,
    artboard: ArtboardKey,
) -> Result<(Instance, Vec<NodeKey>), LoadError> {
    let (file, order) = io::single_artboard_file(doc, artboard);
    let loaded = core::load(&file)?;
    let template = loaded
        .artboards
        .into_iter()
        .next()
        .expect("one artboard in, one out");
    Ok((Instance::new(template), order))
}

fn index_of(order: &[NodeKey]) -> HashMap<NodeKey, NodeId> {
    order
        .iter()
        .enumerate()
        .map(|(i, &k)| (k, NodeId(i as u32)))
        .collect()
}

/// Writes a node's base values into the template. The paint layout must be
/// the one the template was built with.
fn patch_values(template: &mut core::Artboard, id: NodeId, data: &NodeData) {
    let i = id.index();
    let t = &data.transform;
    let props = &mut template.nodes.props;
    for (prop, value) in [
        (NodeProp::X, t.x),
        (NodeProp::Y, t.y),
        (NodeProp::Rotation, t.rotation),
        (NodeProp::ScaleX, t.scale_x),
        (NodeProp::ScaleY, t.scale_y),
        (NodeProp::OriginX, t.origin_x),
        (NodeProp::OriginY, t.origin_y),
        (NodeProp::Opacity, data.opacity),
    ] {
        props[prop as usize][i] = value;
    }

    let range = template.nodes.paints[i];
    let slots = range.fills().chain(range.strokes());
    for (slot, paint) in slots.zip(data.fills.iter().chain(&data.strokes)) {
        let target = &mut template.paints[slot];
        let stops = match target.kind {
            core::PaintKind::Solid(_) => None,
            core::PaintKind::Linear { stops, .. } | core::PaintKind::Radial { stops, .. } => {
                Some(stops)
            }
        };
        target.kind = paint_kind(&paint.kind, stops);
        target.stroke = paint.stroke;
        if let Some(stops) = stops {
            for (slot, stop) in template.stops[stops.range()]
                .iter_mut()
                .zip(paint.kind.stops())
            {
                *slot = GradientStop {
                    offset: stop.offset,
                    color: stop.color.to_color(),
                };
            }
        }
    }
}

fn paint_kind(kind: &PaintKind, stops: Option<StopRange>) -> core::PaintKind {
    let stops = stops.unwrap_or(StopRange { start: 0, len: 0 });
    match kind {
        PaintKind::Solid(c) => core::PaintKind::Solid(c.to_color()),
        PaintKind::Linear { start, end, .. } => core::PaintKind::Linear {
            start: *start,
            end: *end,
            stops,
        },
        PaintKind::Radial { center, radius, .. } => core::PaintKind::Radial {
            center: *center,
            radius: *radius,
            stops,
        },
    }
}

fn shape(geometry: &Geometry) -> core::Shape {
    match geometry {
        Geometry::Group => core::Shape::Group,
        &Geometry::Rect { w, h, r } => core::Shape::Rect { w, h, r },
        &Geometry::Ellipse { w, h } => core::Shape::Ellipse { w, h },
        Geometry::Path {
            contours,
            fill_rule,
        } => core::Shape::Path {
            contours: contours
                .iter()
                .map(|c| core::Contour {
                    closed: c.closed,
                    vertices: c
                        .vertices
                        .iter()
                        .map(|v| core::Vertex {
                            x: v.x,
                            y: v.y,
                            in_handle: v.in_handle,
                            out_handle: v.out_handle,
                        })
                        .collect(),
                })
                .collect(),
            fill_rule: *fill_rule,
        },
    }
}
