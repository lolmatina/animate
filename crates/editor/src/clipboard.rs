//! Copy, paste and duplicate of nodes: subtrees with their tracks.
//!
//! Allowed in both modes: a pasted or duplicated node keeps its base values
//! and, in the same artboard, its tracks, so it animates like the original.

use std::collections::HashSet;

use crate::{
    editor::{EditError, Tx},
    model::*,
};

type Result<T, E = EditError> = std::result::Result<T, E>;

/// Copied nodes, in paint order (bottom first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clipboard {
    /// The artboard they came from: their tracks apply only there.
    pub artboard: Option<ArtboardKey>,
    pub nodes: Vec<ClipNode>,
}

impl Clipboard {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Copies `nodes` of the first node's artboard with their subtrees and
    /// tracks. Nodes inside another copied node's subtree are covered by it;
    /// nodes of other artboards are left out.
    pub fn copy(doc: &Document, nodes: &[NodeKey]) -> Self {
        let Some(artboard) = nodes
            .iter()
            .find(|&&n| doc.is_live_node(n))
            .map(|&n| doc.nodes[n].artboard)
        else {
            return Self::default();
        };
        let set: HashSet<NodeKey> = nodes.iter().copied().collect();
        let nodes = doc
            .preorder(artboard)
            .into_iter()
            .filter(|n| set.contains(n))
            .filter(|&n| {
                !std::iter::successors(doc.nodes[n].parent, |&p| doc.nodes[p].parent)
                    .any(|a| set.contains(&a))
            })
            .map(|n| ClipNode::copy(doc, n))
            .collect();
        Self {
            artboard: Some(artboard),
            nodes,
        }
    }

    /// How many top-level nodes it holds.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
}

/// A copied node: its data, its children and its tracks.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipNode {
    pub data: NodeData,
    pub children: Vec<ClipNode>,
    pub tracks: Vec<ClipTrack>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipTrack {
    pub animation: AnimationKey,
    pub prop: PropPath,
    pub keys: Vec<Key>,
}

impl ClipNode {
    fn copy(doc: &Document, node: NodeKey) -> Self {
        let n = &doc.nodes[node];
        let tracks = doc.artboards[n.artboard]
            .animations
            .iter()
            .flat_map(|&a| {
                doc.animations[a]
                    .tracks
                    .iter()
                    .filter(|t| t.node == node)
                    .map(move |t| ClipTrack {
                        animation: a,
                        prop: t.prop,
                        keys: t.keys.clone(),
                    })
            })
            .collect();
        Self {
            data: n.data.clone(),
            children: n.children.iter().map(|&c| Self::copy(doc, c)).collect(),
            tracks,
        }
    }
}

impl Tx<'_> {
    /// Pastes copied nodes at `index` among the children of `parent` (or
    /// the artboard's root nodes), in their order. Their tracks come along
    /// when the artboard is the one they were copied from. IDs that are
    /// taken are replaced. Returns the new top-level nodes; they become the
    /// selection.
    pub fn paste_nodes(
        &mut self,
        clip: &Clipboard,
        artboard: ArtboardKey,
        parent: Option<NodeKey>,
        index: usize,
    ) -> Result<Vec<NodeKey>> {
        let with_tracks = clip.artboard == Some(artboard);
        let mut pasted = Vec::new();
        for (i, node) in clip.nodes.iter().enumerate() {
            pasted.push(self.insert_clip(artboard, parent, index + i, node, with_tracks)?);
        }
        self.selection = crate::Selection::nodes(pasted.clone());
        Ok(pasted)
    }

    /// Copies each node (with its subtree and tracks) right above itself.
    /// Nodes inside another duplicated node's subtree are covered by it.
    /// Returns the copies, which become the selection.
    pub fn duplicate_nodes(&mut self, nodes: &[NodeKey]) -> Result<Vec<NodeKey>> {
        for &node in nodes {
            self.live_node(node)?;
        }
        let set: HashSet<NodeKey> = nodes.iter().copied().collect();
        let mut copies = Vec::new();
        for &node in nodes {
            if self.ancestors(node).any(|a| set.contains(&a)) {
                continue;
            }
            let clip = ClipNode::copy(self.doc, node);
            let n = &self.doc.nodes[node];
            let (artboard, parent) = (n.artboard, n.parent);
            let at = self
                .doc
                .siblings(artboard, parent)
                .iter()
                .position(|&k| k == node)
                .expect("attached");
            copies.push(self.insert_clip(artboard, parent, at + 1, &clip, true)?);
        }
        self.selection = crate::Selection::nodes(copies.clone());
        Ok(copies)
    }

    /// Inserts a copied subtree (in either mode). Taken IDs are replaced,
    /// with the artboard's IDs collected once for the whole subtree.
    pub(crate) fn insert_clip(
        &mut self,
        artboard: ArtboardKey,
        parent: Option<NodeKey>,
        index: usize,
        clip: &ClipNode,
        with_tracks: bool,
    ) -> Result<NodeKey> {
        self.live_artboard(artboard)?;
        let mut ids = self.doc.id_pool(artboard);
        self.insert_clip_with(&mut ids, artboard, parent, index, clip, with_tracks)
    }

    fn insert_clip_with(
        &mut self,
        ids: &mut IdPool,
        artboard: ArtboardKey,
        parent: Option<NodeKey>,
        index: usize,
        clip: &ClipNode,
        with_tracks: bool,
    ) -> Result<NodeKey> {
        let mut data = clip.data.clone();
        data.id = ids.claim(&data.id);
        let node = self.attach_new_node(artboard, parent, index, data)?;
        if with_tracks {
            for track in &clip.tracks {
                if !self.doc.is_live_animation(track.animation)
                    || self.doc.animations[track.animation].artboard != artboard
                {
                    continue;
                }
                let keys = track
                    .keys
                    .iter()
                    .map(|k| Key {
                        id: self.new_key_id(),
                        ..*k
                    })
                    .collect();
                self.set_track(track.animation, node, track.prop, Some(keys))?;
            }
        }
        for (i, child) in clip.children.iter().enumerate() {
            self.insert_clip_with(ids, artboard, Some(node), i, child, with_tracks)?;
        }
        Ok(node)
    }
}
