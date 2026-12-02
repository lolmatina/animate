//! What changed since the host last asked: drives projection updates,
//! rendering and the UI's subscriptions (`docs/design/phase-2-editor.md` §3).

use std::collections::BTreeSet;

use crate::model::{AnimationKey, ArtboardKey, NodeKey};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangeSet {
    /// Artboards were added, removed or reordered.
    pub artboard_list: bool,
    /// Artboards whose own data (size, background, name, position, guides)
    /// changed.
    pub artboards: BTreeSet<ArtboardKey>,
    /// Artboards whose node tree or template layout changed (nodes added,
    /// removed, moved, hidden, clip toggled, paints added or removed):
    /// their projection is rebuilt.
    pub structure: BTreeSet<ArtboardKey>,
    /// Nodes whose data changed in any way (for the UI).
    pub nodes: BTreeSet<NodeKey>,
    /// Nodes whose transform, opacity or paint values changed, with the same
    /// paint layout: patched in place.
    pub values: BTreeSet<NodeKey>,
    /// Nodes whose geometry changed, keeping its kind: their path is
    /// rebuilt.
    pub geometry: BTreeSet<NodeKey>,
    /// Animations whose data, tracks or keys changed, or that were added or
    /// removed.
    pub animations: BTreeSet<AnimationKey>,
    /// Artboards whose layer expansion changed (editor state; nothing to
    /// project).
    pub expanded: BTreeSet<ArtboardKey>,
    pub selection: bool,
    /// Undo or redo availability, or the saved state, may have changed.
    pub history: bool,
    /// The document changed.
    pub document: bool,
    /// The playhead was set (scrub, step, seek, pause, end of playback) or
    /// playback started or stopped. Not set for every played frame.
    pub time: bool,
    /// Design/Animate mode or the chosen animation changed.
    pub mode: bool,
    /// The timeline's rows or view changed (workspace state).
    pub timeline: bool,
}

impl ChangeSet {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn merge(&mut self, other: ChangeSet) {
        self.artboard_list |= other.artboard_list;
        self.artboards.extend(other.artboards);
        self.structure.extend(other.structure);
        self.nodes.extend(other.nodes);
        self.values.extend(other.values);
        self.geometry.extend(other.geometry);
        self.animations.extend(other.animations);
        self.expanded.extend(other.expanded);
        self.selection |= other.selection;
        self.history |= other.history;
        self.document |= other.document;
        self.time |= other.time;
        self.mode |= other.mode;
        self.timeline |= other.timeline;
    }
}
