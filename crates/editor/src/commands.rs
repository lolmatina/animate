//! Commands: high-level edits that check their arguments and emit ops
//! through a transaction (`Editor::apply`, `Editor::update`).
//!
//! Value checks here mirror the runtime loader's, because value edits patch
//! the projection without going through the loader. Structural edits are
//! also checked by the loader when the projection is rebuilt.

use std::collections::HashSet;

use crate::{
    editor::{EditError, Tx, invalid},
    keying::{EditMode, SAME_TIME},
    model::*,
    ops::Op,
};

type Result<T, E = EditError> = std::result::Result<T, E>;

impl Tx<'_> {
    pub fn new_key_id(&mut self) -> KeyId {
        self.doc.new_key_id()
    }

    /// Adds an artboard at the end of the list. An empty or taken ID is
    /// replaced with a free one.
    pub fn add_artboard(&mut self, mut data: ArtboardData) -> Result<ArtboardKey> {
        self.design_only("add artboards")?;
        if data.id.is_empty() || self.doc.artboards().any(|(_, a)| a.data.id == data.id) {
            data.id = self.doc.unused_artboard_id();
        }
        check_artboard(&data)?;
        let key = self.doc.artboards.insert(Artboard {
            data,
            children: Vec::new(),
            animations: Vec::new(),
            attached: false,
        });
        let index = self.doc.artboard_order.len();
        self.push(Op::AttachArtboard {
            artboard: key,
            index,
        });
        Ok(key)
    }

    pub fn set_artboard(&mut self, artboard: ArtboardKey, data: ArtboardData) -> Result<()> {
        let current = self.live_artboard(artboard)?;
        if current.data == data {
            return Ok(());
        }
        let c = &current.data;
        if c.width != data.width || c.height != data.height || c.background != data.background {
            self.design_only("change an artboard's size or background")?;
        }
        if self
            .doc
            .artboards()
            .any(|(k, a)| k != artboard && a.data.id == data.id)
        {
            return invalid(format!("artboard id '{}' is taken", data.id));
        }
        check_artboard(&data)?;
        self.push(Op::SetArtboard {
            artboard,
            data: Box::new(data),
        });
        Ok(())
    }

    /// Removes an artboard with its nodes and animations.
    pub fn delete_artboard(&mut self, artboard: ArtboardKey) -> Result<()> {
        self.design_only("delete artboards")?;
        self.live_artboard(artboard)?;
        self.push(Op::DetachArtboard { artboard });
        Ok(())
    }

    /// Adds a node at `index` among the children of `parent` (a group), or
    /// among the artboard's root nodes. An empty or taken ID is replaced
    /// with a free one.
    pub fn add_node(
        &mut self,
        artboard: ArtboardKey,
        parent: Option<NodeKey>,
        index: usize,
        data: NodeData,
    ) -> Result<NodeKey> {
        self.design_only("add layers")?;
        self.insert_node(artboard, parent, index, data)
    }

    /// [`Self::add_node`] in either mode (paste and duplicate).
    pub(crate) fn insert_node(
        &mut self,
        artboard: ArtboardKey,
        parent: Option<NodeKey>,
        index: usize,
        mut data: NodeData,
    ) -> Result<NodeKey> {
        self.live_artboard(artboard)?;
        if data.id.is_empty() || self.id_taken(artboard, &data.id, None) {
            data.id = self.doc.unused_id(artboard, "n");
        }
        self.attach_new_node(artboard, parent, index, data)
    }

    /// Adds a node whose ID the caller has made unique in the artboard (with
    /// an [`IdPool`]), in a live artboard.
    pub(crate) fn attach_new_node(
        &mut self,
        artboard: ArtboardKey,
        parent: Option<NodeKey>,
        index: usize,
        data: NodeData,
    ) -> Result<NodeKey> {
        if let Some(p) = parent {
            self.check_parent(artboard, p)?;
        }
        check_node(&data)?;
        let key = self.doc.nodes.insert(Node {
            data,
            artboard,
            parent,
            children: Vec::new(),
            attached: false,
        });
        self.push(Op::AttachNode {
            node: key,
            artboard,
            parent,
            index,
        });
        Ok(key)
    }

    /// Sets a node's data: its base values in Design mode; in Animate mode,
    /// keys at the playhead for changed animatable properties (see
    /// [`crate::keying`]).
    pub fn set_node(&mut self, node: NodeKey, data: NodeData) -> Result<()> {
        match self.mode {
            EditMode::Design => self.set_node_base(node, data),
            EditMode::Animate { animation, time } => {
                self.set_node_keyed(animation, time, node, data)
            }
        }
    }

    /// Sets a node's base data, whatever the mode.
    pub(crate) fn set_node_base(&mut self, node: NodeKey, data: NodeData) -> Result<()> {
        let current = self.live_node(node)?;
        if current.data == data {
            return Ok(());
        }
        let artboard = current.artboard;
        if data.id != current.data.id && self.id_taken(artboard, &data.id, Some(node)) {
            return invalid(format!("id '{}' is taken", data.id));
        }
        if !data.is_group() && !current.children.is_empty() {
            return invalid("a node with children must stay a group");
        }
        check_node(&data)?;
        self.push(Op::SetNode {
            node,
            data: Box::new(data),
        });
        Ok(())
    }

    /// Removes nodes with their subtrees and every track that animates
    /// them. Nodes inside another removed node's subtree are covered by it.
    /// Allowed in Animate mode too (undo brings the tracks back).
    pub fn delete_nodes(&mut self, nodes: &[NodeKey]) -> Result<()> {
        for &node in nodes {
            self.live_node(node)?;
        }
        let set: HashSet<NodeKey> = nodes.iter().copied().collect();
        for &node in nodes {
            let covered = self.ancestors(node).any(|a| set.contains(&a));
            if covered || !self.doc.nodes[node].attached {
                continue;
            }
            let subtree: HashSet<NodeKey> = self.doc.subtree(node).into_iter().collect();
            let artboard = self.doc.nodes[node].artboard;
            let animations = self.doc.artboards[artboard].animations.clone();
            for animation in animations {
                let doomed: Vec<(NodeKey, PropPath)> = self.doc.animations[animation]
                    .tracks
                    .iter()
                    .filter(|t| subtree.contains(&t.node))
                    .map(|t| (t.node, t.prop))
                    .collect();
                for (node, prop) in doomed {
                    self.push(Op::SetTrack {
                        animation,
                        node,
                        prop,
                        keys: None,
                        index: 0,
                    });
                }
            }
            self.push(Op::DetachNode { node });
        }
        Ok(())
    }

    /// Moves a node to `index` among the children of `parent` (a group) or
    /// the artboard's root nodes, in the same artboard. `index` counts in
    /// the list without the moved node.
    pub fn move_node(
        &mut self,
        node: NodeKey,
        parent: Option<NodeKey>,
        index: usize,
    ) -> Result<()> {
        self.design_only("reorder layers")?;
        let artboard = self.live_node(node)?.artboard;
        if let Some(p) = parent {
            self.check_parent(artboard, p)?;
            if p == node || self.ancestors(p).any(|a| a == node) {
                return invalid("cannot move a node into its own subtree");
            }
        }
        let current = &self.doc.nodes[node];
        let siblings = self.doc.siblings(artboard, current.parent);
        let at = siblings.iter().position(|&k| k == node).expect("attached");
        if current.parent == parent && at == index.min(siblings.len() - 1) {
            return Ok(());
        }
        self.push(Op::DetachNode { node });
        self.push(Op::AttachNode {
            node,
            artboard,
            parent,
            index,
        });
        Ok(())
    }

    /// Adds an animation at the end of the artboard's list. An empty or
    /// taken ID is replaced with a free one.
    pub fn add_animation(
        &mut self,
        artboard: ArtboardKey,
        mut data: AnimationData,
    ) -> Result<AnimationKey> {
        self.live_artboard(artboard)?;
        if data.id.is_empty() || self.id_taken(artboard, &data.id, None) {
            data.id = self.doc.unused_id(artboard, "a");
        }
        check_animation(&data)?;
        let key = self.doc.animations.insert(Animation {
            data,
            artboard,
            tracks: Vec::new(),
            attached: false,
        });
        let index = self.doc.artboards[artboard].animations.len();
        self.push(Op::AttachAnimation {
            animation: key,
            index,
        });
        Ok(key)
    }

    pub fn set_animation(&mut self, animation: AnimationKey, data: AnimationData) -> Result<()> {
        let current = self.live_animation(animation)?;
        if current.data == data {
            return Ok(());
        }
        let artboard = current.artboard;
        let taken = self
            .doc
            .preorder(artboard)
            .iter()
            .any(|&n| self.doc.nodes[n].data.id == data.id)
            || self.doc.artboards[artboard]
                .animations
                .iter()
                .any(|&a| a != animation && self.doc.animations[a].data.id == data.id);
        if taken {
            return invalid(format!("id '{}' is taken", data.id));
        }
        check_animation(&data)?;
        self.push(Op::SetAnimation {
            animation,
            data: Box::new(data),
        });
        Ok(())
    }

    pub fn delete_animation(&mut self, animation: AnimationKey) -> Result<()> {
        self.live_animation(animation)?;
        self.push(Op::DetachAnimation { animation });
        Ok(())
    }

    /// Sets a key at time `t` on the track `(node, prop)`, creating the track
    /// if needed. A key already at `t` gets the new value and ease and keeps
    /// its ID.
    pub fn set_key(
        &mut self,
        animation: AnimationKey,
        node: NodeKey,
        prop: PropPath,
        t: f32,
        v: KeyValue,
        ease: Ease,
    ) -> Result<KeyId> {
        let artboard = self.live_animation(animation)?.artboard;
        if self.live_node(node)?.artboard != artboard {
            return invalid("the node is in another artboard");
        }
        if !t.is_finite() {
            return invalid("key time is out of range");
        }
        check_key_value(prop, v)?;
        check_ease(ease)?;
        let mut keys = self.track_keys(animation, node, prop).unwrap_or_default();
        let id = match keys.iter_mut().find(|k| (k.t - t).abs() < SAME_TIME) {
            Some(key) => {
                key.v = v;
                key.ease = ease;
                key.id
            }
            None => {
                let id = self.new_key_id();
                let at = keys.partition_point(|k| k.t <= t);
                keys.insert(at, Key { id, t, v, ease });
                id
            }
        };
        self.set_track(animation, node, prop, Some(keys))?;
        Ok(id)
    }

    /// Removes keys by ID; a track left without keys is removed.
    pub fn delete_keys(&mut self, ids: &[KeyId]) -> Result<()> {
        let ids: HashSet<KeyId> = ids.iter().copied().collect();
        let mut edits = Vec::new();
        for (_, artboard) in self.doc.artboards() {
            for &animation in &artboard.animations {
                for track in &self.doc.animations[animation].tracks {
                    if track.keys.iter().any(|k| ids.contains(&k.id)) {
                        let keys: Vec<Key> = track
                            .keys
                            .iter()
                            .filter(|k| !ids.contains(&k.id))
                            .copied()
                            .collect();
                        edits.push((animation, track.node, track.prop, keys));
                    }
                }
            }
        }
        for (animation, node, prop, keys) in edits {
            let keys = (!keys.is_empty()).then_some(keys);
            self.set_track(animation, node, prop, keys)?;
        }
        Ok(())
    }

    /// Replaces a track's keys (sorted by time), or removes the track. A new
    /// track goes at the end of the animation's list.
    pub fn set_track(
        &mut self,
        animation: AnimationKey,
        node: NodeKey,
        prop: PropPath,
        keys: Option<Vec<Key>>,
    ) -> Result<()> {
        self.live_animation(animation)?;
        let current = self.track_keys(animation, node, prop);
        if current == keys {
            return Ok(());
        }
        if let Some(keys) = &keys {
            if keys.is_empty() {
                return invalid("a track needs at least one key");
            }
            if keys.windows(2).any(|w| w[1].t < w[0].t) {
                return invalid("key times must not decrease");
            }
            for key in keys {
                if !key.t.is_finite() {
                    return invalid("key time is out of range");
                }
                check_key_value(prop, key.v)?;
                check_ease(key.ease)?;
            }
        }
        let index = self.doc.animations[animation].tracks.len();
        self.push(Op::SetTrack {
            animation,
            node,
            prop,
            keys,
            index,
        });
        Ok(())
    }

    fn track_keys(
        &self,
        animation: AnimationKey,
        node: NodeKey,
        prop: PropPath,
    ) -> Option<Vec<Key>> {
        self.doc.animations[animation]
            .tracks
            .iter()
            .find(|t| t.node == node && t.prop == prop)
            .map(|t| t.keys.clone())
    }

    pub(crate) fn live_artboard(&self, key: ArtboardKey) -> Result<&Artboard> {
        match self.doc.artboards.get(key) {
            Some(a) if a.attached => Ok(a),
            _ => invalid("no such artboard"),
        }
    }

    pub(crate) fn live_node(&self, key: NodeKey) -> Result<&Node> {
        if self.doc.is_live_node(key) {
            Ok(&self.doc.nodes[key])
        } else {
            invalid("no such node")
        }
    }

    fn live_animation(&self, key: AnimationKey) -> Result<&Animation> {
        if self.doc.is_live_animation(key) {
            Ok(&self.doc.animations[key])
        } else {
            invalid("no such animation")
        }
    }

    fn check_parent(&self, artboard: ArtboardKey, parent: NodeKey) -> Result<()> {
        let p = self.live_node(parent)?;
        if p.artboard != artboard {
            return invalid("the parent is in another artboard");
        }
        if !p.data.is_group() {
            return invalid("the parent is not a group");
        }
        Ok(())
    }

    pub(crate) fn ancestors(&self, node: NodeKey) -> impl Iterator<Item = NodeKey> + '_ {
        std::iter::successors(self.doc.nodes[node].parent, |&p| self.doc.nodes[p].parent)
    }

    /// True when a node (other than `except`) or animation of the artboard
    /// uses `id`.
    fn id_taken(&self, artboard: ArtboardKey, id: &str, except: Option<NodeKey>) -> bool {
        self.doc
            .preorder(artboard)
            .iter()
            .any(|&n| Some(n) != except && self.doc.nodes[n].data.id == id)
            || self.doc.artboards[artboard]
                .animations
                .iter()
                .any(|&a| self.doc.animations[a].data.id == id)
    }
}

fn finite(values: &[f32], what: &str) -> Result<()> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        invalid(format!("{what} is out of range"))
    }
}

fn non_negative(v: f32, what: &str) -> Result<()> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        invalid(format!("{what} must be zero or positive"))
    }
}

fn check_artboard(data: &ArtboardData) -> Result<()> {
    non_negative(data.width, "width")?;
    non_negative(data.height, "height")?;
    finite(&data.position, "position")?;
    finite(
        &data.guides.iter().map(|g| g.position).collect::<Vec<_>>(),
        "guide",
    )
}

fn check_animation(data: &AnimationData) -> Result<()> {
    non_negative(data.duration, "duration")?;
    if let Some(fps) = data.fps {
        if !(fps.is_finite() && fps > 0.0) {
            return invalid("fps must be positive");
        }
    }
    Ok(())
}

/// The loader's value rules, for edits that skip it.
pub(crate) fn check_node(data: &NodeData) -> Result<()> {
    let t = &data.transform;
    finite(
        &[
            t.x, t.y, t.rotation, t.scale_x, t.scale_y, t.origin_x, t.origin_y,
        ],
        "transform",
    )?;
    if !(0.0..=1.0).contains(&data.opacity) {
        return invalid("opacity must be between 0 and 1");
    }
    match &data.geometry {
        Geometry::Group => {
            if !data.fills.is_empty() || !data.strokes.is_empty() {
                return invalid("groups cannot have fills or strokes");
            }
            if data.clip {
                return invalid("only shapes can clip, not groups");
            }
        }
        &Geometry::Rect { w, h, r } => {
            non_negative(w, "w")?;
            non_negative(h, "h")?;
            non_negative(r, "r")?;
        }
        &Geometry::Ellipse { w, h } => {
            non_negative(w, "w")?;
            non_negative(h, "h")?;
        }
        Geometry::Path { contours, .. } => {
            for v in contours.iter().flat_map(|c| &c.vertices) {
                finite(&[v.x, v.y], "vertex")?;
                for handle in [v.in_handle, v.out_handle].into_iter().flatten() {
                    finite(&handle, "handle")?;
                }
            }
        }
    }
    for paint in &data.fills {
        if paint.stroke.is_some() {
            return invalid("fills cannot have stroke settings");
        }
        check_paint(paint)?;
    }
    for paint in &data.strokes {
        let Some(stroke) = paint.stroke else {
            return invalid("strokes need stroke settings");
        };
        non_negative(stroke.width, "width")?;
        non_negative(stroke.miter_limit, "miterLimit")?;
        check_paint(paint)?;
    }
    Ok(())
}

fn check_paint(paint: &Paint) -> Result<()> {
    let stops = match &paint.kind {
        PaintKind::Solid(_) => return Ok(()),
        PaintKind::Linear { start, end, stops } => {
            finite(start, "start")?;
            finite(end, "end")?;
            stops
        }
        PaintKind::Radial {
            center,
            radius,
            stops,
        } => {
            finite(center, "center")?;
            non_negative(*radius, "radius")?;
            stops
        }
    };
    if stops.is_empty() {
        return invalid("gradient needs at least one stop");
    }
    let mut previous = 0.0;
    for stop in stops {
        if !(0.0..=1.0).contains(&stop.offset) || stop.offset < previous {
            return invalid("stop offsets must be between 0 and 1, in increasing order");
        }
        previous = stop.offset;
    }
    Ok(())
}

fn check_key_value(prop: PropPath, v: KeyValue) -> Result<()> {
    match (v, prop.is_color()) {
        (KeyValue::Color(_), true) => Ok(()),
        (KeyValue::Number(n), false) => finite(&[n], "value"),
        (_, true) => invalid("value must be a color"),
        (_, false) => invalid("value must be a number"),
    }
}

fn check_ease(ease: Ease) -> Result<()> {
    if let Ease::Cubic(p @ [x1, _, x2, _]) = ease {
        if p.iter().any(|v| !v.is_finite())
            || !(0.0..=1.0).contains(&x1)
            || !(0.0..=1.0).contains(&x2)
        {
            return invalid("ease x1 and x2 must be between 0 and 1");
        }
    }
    Ok(())
}
