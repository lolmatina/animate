//! Primitive document edits. Applying an op returns its inverse, so a
//! transaction can be undone by applying the inverses in reverse order.
//!
//! Ops never remove anything from the slot maps: detaching keeps the item
//! (and its subtree) so that attaching it again restores the same keys.

use std::mem;

use crate::{changes::ChangeSet, model::*};

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Replaces a node's data.
    SetNode {
        node: NodeKey,
        data: Box<NodeData>,
    },
    /// Inserts a detached node (with its subtree) at `index` among the
    /// children of `parent`, or among the artboard's root nodes.
    AttachNode {
        node: NodeKey,
        artboard: ArtboardKey,
        parent: Option<NodeKey>,
        index: usize,
    },
    DetachNode {
        node: NodeKey,
    },
    SetArtboard {
        artboard: ArtboardKey,
        data: Box<ArtboardData>,
    },
    /// Inserts a detached artboard at `index` in the file's artboard list.
    AttachArtboard {
        artboard: ArtboardKey,
        index: usize,
    },
    DetachArtboard {
        artboard: ArtboardKey,
    },
    SetAnimation {
        animation: AnimationKey,
        data: Box<AnimationData>,
    },
    /// Inserts a detached animation at `index` in its artboard's list.
    AttachAnimation {
        animation: AnimationKey,
        index: usize,
    },
    DetachAnimation {
        animation: AnimationKey,
    },
    /// Sets the keys of the track `(node, prop)` of an animation. `None`
    /// removes the track; a new track is inserted at `index`.
    SetTrack {
        animation: AnimationKey,
        node: NodeKey,
        prop: PropPath,
        keys: Option<Vec<Key>>,
        index: usize,
    },
}

/// How a node's data changed, from the projection's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NodeChange {
    /// Only editor data (name, locked, expanded).
    Editor,
    Values,
    Geometry,
    Structure,
}

impl Document {
    /// Applies `op` and returns its inverse, recording what changed.
    ///
    /// # Panics
    /// On keys that do not exist, or attach/detach of an item in the wrong
    /// state. Ops are only built by commands, which check this.
    pub(crate) fn apply(&mut self, op: Op, changes: &mut ChangeSet) -> Op {
        changes.document = true;
        match op {
            Op::SetNode { node, data } => {
                let n = &mut self.nodes[node];
                let change = classify(&n.data, &data);
                let old = mem::replace(&mut n.data, *data);
                changes.nodes.insert(node);
                let artboard = n.artboard;
                if change >= NodeChange::Structure {
                    changes.structure.insert(artboard);
                } else if change == NodeChange::Geometry {
                    changes.geometry.insert(node);
                    changes.values.insert(node);
                } else if change == NodeChange::Values {
                    changes.values.insert(node);
                }
                Op::SetNode {
                    node,
                    data: Box::new(old),
                }
            }
            Op::AttachNode {
                node,
                artboard,
                parent,
                index,
            } => {
                assert!(!self.nodes[node].attached, "node already attached");
                for k in self.subtree(node) {
                    self.nodes[k].artboard = artboard;
                }
                let n = &mut self.nodes[node];
                n.parent = parent;
                n.attached = true;
                let siblings = match parent {
                    Some(p) => &mut self.nodes[p].children,
                    None => &mut self.artboards[artboard].children,
                };
                siblings.insert(index.min(siblings.len()), node);
                changes.structure.insert(artboard);
                changes.nodes.insert(node);
                Op::DetachNode { node }
            }
            Op::DetachNode { node } => {
                let n = &mut self.nodes[node];
                assert!(n.attached, "node already detached");
                n.attached = false;
                let (artboard, parent) = (n.artboard, n.parent);
                let siblings = match parent {
                    Some(p) => &mut self.nodes[p].children,
                    None => &mut self.artboards[artboard].children,
                };
                let index = siblings
                    .iter()
                    .position(|&k| k == node)
                    .expect("attached node is in its parent's children");
                siblings.remove(index);
                changes.structure.insert(artboard);
                changes.nodes.insert(node);
                Op::AttachNode {
                    node,
                    artboard,
                    parent,
                    index,
                }
            }
            Op::SetArtboard { artboard, data } => {
                let old = mem::replace(&mut self.artboards[artboard].data, *data);
                changes.artboards.insert(artboard);
                Op::SetArtboard {
                    artboard,
                    data: Box::new(old),
                }
            }
            Op::AttachArtboard { artboard, index } => {
                let a = &mut self.artboards[artboard];
                assert!(!a.attached, "artboard already attached");
                a.attached = true;
                let index = index.min(self.artboard_order.len());
                self.artboard_order.insert(index, artboard);
                changes.artboard_list = true;
                changes.structure.insert(artboard);
                Op::DetachArtboard { artboard }
            }
            Op::DetachArtboard { artboard } => {
                let a = &mut self.artboards[artboard];
                assert!(a.attached, "artboard already detached");
                a.attached = false;
                let index = self
                    .artboard_order
                    .iter()
                    .position(|&k| k == artboard)
                    .expect("attached artboard is listed");
                self.artboard_order.remove(index);
                changes.artboard_list = true;
                changes.structure.insert(artboard);
                Op::AttachArtboard { artboard, index }
            }
            Op::SetAnimation { animation, data } => {
                let old = mem::replace(&mut self.animations[animation].data, *data);
                changes.animations.insert(animation);
                Op::SetAnimation {
                    animation,
                    data: Box::new(old),
                }
            }
            Op::AttachAnimation { animation, index } => {
                let a = &mut self.animations[animation];
                assert!(!a.attached, "animation already attached");
                a.attached = true;
                let list = &mut self.artboards[a.artboard].animations;
                list.insert(index.min(list.len()), animation);
                changes.animations.insert(animation);
                Op::DetachAnimation { animation }
            }
            Op::DetachAnimation { animation } => {
                let a = &mut self.animations[animation];
                assert!(a.attached, "animation already detached");
                a.attached = false;
                let list = &mut self.artboards[a.artboard].animations;
                let index = list
                    .iter()
                    .position(|&k| k == animation)
                    .expect("attached animation is listed");
                list.remove(index);
                changes.animations.insert(animation);
                Op::AttachAnimation { animation, index }
            }
            Op::SetTrack {
                animation,
                node,
                prop,
                keys,
                index,
            } => {
                let tracks = &mut self.animations[animation].tracks;
                let found = tracks.iter().position(|t| t.node == node && t.prop == prop);
                let old = found.map(|i| tracks.remove(i).keys);
                let at = found.unwrap_or(index).min(tracks.len());
                if let Some(keys) = keys {
                    tracks.insert(at, Track { node, prop, keys });
                }
                changes.animations.insert(animation);
                Op::SetTrack {
                    animation,
                    node,
                    prop,
                    keys: old,
                    index: at,
                }
            }
        }
    }
}

fn classify(old: &NodeData, new: &NodeData) -> NodeChange {
    if old.id != new.id
        || old.hidden != new.hidden
        || old.clip != new.clip
        || mem::discriminant(&old.geometry) != mem::discriminant(&new.geometry)
        || paint_layout(old) != paint_layout(new)
    {
        return NodeChange::Structure;
    }
    if old.geometry != new.geometry {
        return NodeChange::Geometry;
    }
    if old.transform != new.transform
        || old.opacity != new.opacity
        || old.fills != new.fills
        || old.strokes != new.strokes
    {
        return NodeChange::Values;
    }
    NodeChange::Editor
}

type PaintLayout = Vec<(mem::Discriminant<PaintKind>, usize)>;

/// What the runtime template's arrays depend on: the kinds of the fills and
/// of the strokes, and their gradient stop counts.
fn paint_layout(data: &NodeData) -> (PaintLayout, PaintLayout) {
    let layout = |paints: &[Paint]| {
        paints
            .iter()
            .map(|p| (mem::discriminant(&p.kind), p.kind.stops().len()))
            .collect()
    };
    (layout(&data.fills), layout(&data.strokes))
}
