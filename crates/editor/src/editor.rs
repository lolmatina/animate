//! The editor: document, history, selection and projections, changed only
//! through transactions (`docs/design/phase-2-editor.md` §2).

use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use animate_core::LoadError;

use crate::{
    changes::ChangeSet,
    io::{self, Mode},
    keying::EditMode,
    model::*,
    ops::Op,
    projection::Projection,
};

/// Most transactions kept for undo.
pub const HISTORY_LIMIT: usize = 500;

/// Editor state: what is selected. Not part of the document; transactions
/// store it so undo and redo restore it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// Selected nodes, in selection order.
    pub nodes: Vec<NodeKey>,
    /// Selected keyframes (timeline).
    pub keys: Vec<KeyId>,
    /// An artboard selected as a whole (its frame or its layers-panel row),
    /// when no node is.
    pub artboard: Option<ArtboardKey>,
    /// Selected vertices of the one selected path (path edit mode).
    pub vertices: Vec<VertexRef>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.keys.is_empty() && self.artboard.is_none()
    }

    /// One path's vertices.
    pub fn vertices(node: NodeKey, vertices: Vec<VertexRef>) -> Self {
        Self {
            nodes: vec![node],
            vertices,
            ..Self::default()
        }
    }

    pub fn nodes(nodes: Vec<NodeKey>) -> Self {
        Self {
            nodes,
            ..Self::default()
        }
    }

    /// Drops whatever is no longer in the document.
    fn sanitize(&mut self, doc: &Document) {
        self.nodes.retain(|&n| doc.is_live_node(n));
        if !self.nodes.is_empty() {
            self.artboard = None;
        }
        self.artboard = self
            .artboard
            .filter(|&a| doc.artboard(a).is_some_and(|a| a.attached));
        let mut seen = HashSet::new();
        self.nodes.retain(|&n| seen.insert(n));
        match (&self.nodes[..], self.vertices.is_empty()) {
            (_, true) => {}
            ([node], false) => match &doc.nodes[*node].data.geometry {
                Geometry::Path { contours, .. } => {
                    self.vertices.retain(|r| {
                        contours
                            .get(r.contour)
                            .is_some_and(|c| r.index < c.vertices.len())
                    });
                    self.vertices.sort();
                    self.vertices.dedup();
                }
                _ => self.vertices.clear(),
            },
            _ => self.vertices.clear(),
        }
        if !self.keys.is_empty() {
            let live: HashSet<KeyId> = doc
                .artboards()
                .flat_map(|(_, a)| a.animations.iter())
                .flat_map(|&a| doc.animations[a].tracks.iter())
                .flat_map(|t| t.keys.iter().map(|k| k.id))
                .collect();
            let mut seen = HashSet::new();
            self.keys.retain(|k| live.contains(k) && seen.insert(*k));
        }
    }
}

/// Why an edit was refused. The document is unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum EditError {
    /// The command's arguments do not make sense for the document.
    Invalid(String),
    /// The result would not load in the runtime.
    Load(LoadError),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::Load(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for EditError {}

impl From<LoadError> for EditError {
    fn from(err: LoadError) -> Self {
        Self::Load(err)
    }
}

pub(crate) fn invalid<T>(message: impl Into<String>) -> Result<T, EditError> {
    Err(EditError::Invalid(message.into()))
}

/// An edit in progress. Commands push ops through it; each op applies at
/// once, so later steps see the effect of earlier ones.
pub struct Tx<'a> {
    pub(crate) doc: &'a mut Document,
    forward: Vec<Op>,
    backward: Vec<Op>,
    changes: ChangeSet,
    /// The selection after the edit; commands set it.
    pub selection: Selection,
    /// Design (base values) or Animate (keys at the playhead).
    pub(crate) mode: EditMode,
}

impl Tx<'_> {
    pub fn doc(&self) -> &Document {
        self.doc
    }

    /// Applies an op and records it.
    pub(crate) fn push(&mut self, op: Op) {
        let inverse = self.doc.apply(op.clone(), &mut self.changes);
        self.forward.push(op);
        self.backward.push(inverse);
    }
}

/// The ops of an edit (or gesture update) and their inverses, in the order
/// that undoes them (last op's inverse last).
#[derive(Clone, Debug, Default)]
struct Ops {
    forward: Vec<Op>,
    backward: Vec<Op>,
}

impl Ops {
    fn is_empty(&self) -> bool {
        self.forward.is_empty()
    }
}

/// A committed edit.
#[derive(Clone, Debug)]
struct Transaction {
    label: String,
    /// Unique per editor; identifies the saved state.
    serial: u64,
    ops: Ops,
    selection_before: Selection,
    selection_after: Selection,
}

/// A gesture's transaction, kept open across updates.
struct Live {
    label: String,
    /// The fixed first part (`begin_with`), kept across updates.
    base: Ops,
    ops: Ops,
    selection_before: Selection,
    /// The selection after `base`, where each update starts.
    selection_start: Selection,
    selection_after: Selection,
}

impl Live {
    /// `base` then `ops`, as one transaction's ops.
    fn all_ops(&self) -> Ops {
        let mut ops = self.base.clone();
        ops.forward.extend(self.ops.forward.iter().cloned());
        ops.backward.extend(self.ops.backward.iter().cloned());
        ops
    }
}

pub struct Editor {
    doc: Document,
    selection: Selection,
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    live: Option<Live>,
    next_serial: u64,
    /// Serial of the newest undoable transaction when last saved (0: the
    /// opened state; `None`: that transaction was dropped from history).
    saved: Option<u64>,
    projections: HashMap<ArtboardKey, Projection>,
    /// Changes not yet taken by the host.
    changes: ChangeSet,
    mode: EditMode,
}

impl Default for Editor {
    fn default() -> Self {
        Self::with_document(Document::default())
    }
}

impl Editor {
    /// Opens a project or runtime file.
    pub fn open(json: &str) -> Result<Self, LoadError> {
        Ok(Self::with_document(io::open(json)?))
    }

    fn with_document(doc: Document) -> Self {
        let mut editor = Self {
            doc,
            selection: Selection::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            live: None,
            next_serial: 1,
            saved: Some(0),
            projections: HashMap::new(),
            changes: ChangeSet::default(),
            mode: EditMode::Design,
        };
        let opened = ChangeSet {
            artboard_list: true,
            document: true,
            history: true,
            ..ChangeSet::default()
        };
        editor.settle(opened);
        editor
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// File-level editor data (view, active artboard). Not undoable.
    pub fn meta_mut(&mut self) -> &mut FileMeta {
        &mut self.doc.meta
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn projection(&self, artboard: ArtboardKey) -> Option<&Projection> {
        self.projections.get(&artboard)
    }

    pub fn projection_mut(&mut self, artboard: ArtboardKey) -> Option<&mut Projection> {
        self.projections.get_mut(&artboard)
    }

    /// Shows an animation (or base values) of an artboard at `time`. Not an
    /// edit.
    pub fn show_animation(
        &mut self,
        artboard: ArtboardKey,
        animation: Option<AnimationKey>,
        time: f32,
    ) {
        if let Some(p) = self.projections.get_mut(&artboard) {
            p.set_animation(&self.doc, animation, time);
        }
    }

    /// What edits do: change base values, or key an animation at a time.
    /// Not an edit; the workspace keeps it in step with what it shows.
    pub fn set_mode(&mut self, mode: EditMode) {
        self.mode = mode;
    }

    pub fn mode(&self) -> EditMode {
        self.mode
    }

    /// A node's data as the current mode shows it (values at the playhead
    /// in Animate mode).
    pub fn shown_data(&self, node: NodeKey) -> NodeData {
        self.doc.shown_in(node, self.mode)
    }

    /// Everything that changed since the last call.
    pub fn take_changes(&mut self) -> ChangeSet {
        std::mem::take(&mut self.changes)
    }

    /// Replaces the selection. Not an undo step.
    pub fn select(&mut self, selection: Selection) {
        self.set_selection(selection);
    }

    pub fn can_undo(&self) -> bool {
        self.live.is_none() && !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.live.is_none() && !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|t| t.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|t| t.label.as_str())
    }

    /// True when the document differs from the last save (or open).
    pub fn is_dirty(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|l| !l.ops.is_empty() || !l.base.is_empty())
            || self.saved != Some(self.undo.last().map_or(0, |t| t.serial))
    }

    /// Writes the project file without marking it saved (autosave).
    pub fn project_json(&self) -> String {
        io::write(&self.doc, Mode::Save)
    }

    /// Expands or collapses a node in the layers panel. Editor state, not an
    /// undo step; saved with the project.
    pub fn set_expanded(&mut self, node: NodeKey, expanded: bool) {
        let Some(artboard) = self.doc.node(node).map(|n| n.artboard) else {
            return;
        };
        let changed = if expanded {
            self.doc.meta.expanded.insert(node)
        } else {
            self.doc.meta.expanded.remove(&node)
        };
        if changed {
            self.changes.expanded.insert(artboard);
        }
    }

    /// Writes the project file and marks the document saved.
    pub fn save(&mut self) -> String {
        self.saved = Some(self.undo.last().map_or(0, |t| t.serial));
        self.changes.history = true;
        io::write(&self.doc, Mode::Save)
    }

    /// Writes the runtime file, checked with the runtime's loader.
    pub fn export(&self) -> Result<String, LoadError> {
        let json = io::write(&self.doc, Mode::Export);
        animate_core::load_json(&json)?;
        Ok(json)
    }

    /// Runs one edit as one undo step. On error, nothing changes.
    pub fn apply<R>(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Tx) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        assert!(self.live.is_none(), "a gesture is in progress");
        let before = self.selection.clone();
        let (result, ops, selection) = self.run(before.clone(), ChangeSet::default(), edit)?;
        self.set_selection(selection);
        if !ops.is_empty() {
            self.push_history(Transaction {
                label: label.to_owned(),
                serial: 0,
                ops,
                selection_before: before,
                selection_after: self.selection.clone(),
            });
        }
        Ok(result)
    }

    /// Starts a gesture (a drag, scrubbing a number): one undo step,
    /// updated many times.
    pub fn begin(&mut self, label: &str) {
        assert!(self.live.is_none(), "a gesture is in progress");
        self.live = Some(Live {
            label: label.to_owned(),
            base: Ops::default(),
            ops: Ops::default(),
            selection_before: self.selection.clone(),
            selection_start: self.selection.clone(),
            selection_after: self.selection.clone(),
        });
        self.changes.history = true;
    }

    /// Starts a gesture whose first part is `edit`, run once: updates
    /// replace only what comes after it (Alt-drag: duplicate once, then
    /// move the copies). On error, no gesture starts.
    pub fn begin_with<R>(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Tx) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        assert!(self.live.is_none(), "a gesture is in progress");
        let before = self.selection.clone();
        let (result, base, selection) = self.run(before.clone(), ChangeSet::default(), edit)?;
        self.set_selection(selection);
        self.live = Some(Live {
            label: label.to_owned(),
            base,
            ops: Ops::default(),
            selection_before: before,
            selection_start: self.selection.clone(),
            selection_after: self.selection.clone(),
        });
        self.changes.history = true;
        Ok(result)
    }

    /// Replaces the gesture's edit: the previous update is undone, then
    /// `edit` runs from the state before the gesture. On error, the previous
    /// update stays.
    pub fn update<R>(
        &mut self,
        edit: impl FnOnce(&mut Tx) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        let mut live = self.live.take().expect("no gesture in progress");
        let mut undone = ChangeSet::default();
        undo_ops(&mut self.doc, &live.ops, &mut undone);
        match self.run(live.selection_start.clone(), undone, edit) {
            Ok((result, ops, selection)) => {
                live.ops = ops;
                self.set_selection(selection);
                live.selection_after = self.selection.clone();
                self.live = Some(live);
                Ok(result)
            }
            Err(err) => {
                // Back to the previous update.
                let mut redone = ChangeSet::default();
                live.ops = redo_ops(&mut self.doc, &live.ops.forward, &mut redone);
                self.settle(redone);
                self.live = Some(live);
                Err(err)
            }
        }
    }

    /// Ends the gesture as one undo step (none if it changed nothing).
    pub fn commit(&mut self) {
        let live = self.live.take().expect("no gesture in progress");
        self.changes.history = true;
        let ops = live.all_ops();
        if ops.is_empty() {
            return;
        }
        self.push_history(Transaction {
            label: live.label,
            serial: 0,
            ops,
            selection_before: live.selection_before,
            selection_after: live.selection_after,
        });
    }

    /// Ends the gesture, undoing everything it did.
    pub fn cancel(&mut self) {
        let live = self.live.take().expect("no gesture in progress");
        let mut changes = ChangeSet {
            history: true,
            ..ChangeSet::default()
        };
        undo_ops(&mut self.doc, &live.all_ops(), &mut changes);
        self.settle(changes);
        self.set_selection(live.selection_before);
    }

    pub fn is_gesture_active(&self) -> bool {
        self.live.is_some()
    }

    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        let mut t = self.undo.pop().expect("checked");
        let mut changes = ChangeSet {
            history: true,
            ..ChangeSet::default()
        };
        undo_ops(&mut self.doc, &t.ops, &mut changes);
        self.settle(changes);
        self.set_selection(t.selection_before.clone());
        t.selection_before = self.selection.clone();
        self.redo.push(t);
        true
    }

    pub fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        let mut t = self.redo.pop().expect("checked");
        let mut changes = ChangeSet {
            history: true,
            ..ChangeSet::default()
        };
        t.ops = redo_ops(&mut self.doc, &t.ops.forward, &mut changes);
        self.settle(changes);
        self.set_selection(t.selection_after.clone());
        self.undo.push(t);
        true
    }

    /// Runs `edit` from the current document (after `pending` changes the
    /// projections have not seen yet) and syncs the projections. If the
    /// edit fails, or its result does not load, everything it did is undone.
    fn run<R>(
        &mut self,
        selection: Selection,
        pending: ChangeSet,
        edit: impl FnOnce(&mut Tx) -> Result<R, EditError>,
    ) -> Result<(R, Ops, Selection), EditError> {
        let mut tx = Tx {
            doc: &mut self.doc,
            forward: Vec::new(),
            backward: Vec::new(),
            changes: pending,
            selection,
            mode: self.mode,
        };
        let result = edit(&mut tx);
        let Tx {
            forward,
            backward,
            mut changes,
            selection,
            ..
        } = tx;
        let ops = Ops { forward, backward };
        let result = result.and_then(|r| match self.sync_projections(&changes) {
            Ok(()) => Ok(r),
            Err(err) => Err(EditError::Load(err)),
        });
        match result {
            Ok(r) => {
                self.changes.merge(changes);
                Ok((r, ops, selection))
            }
            Err(err) => {
                undo_ops(&mut self.doc, &ops, &mut changes);
                self.settle(changes);
                Err(err)
            }
        }
    }

    /// Syncs the projections with changes that must load (states that
    /// loaded before) and hands them to the host.
    fn settle(&mut self, changes: ChangeSet) {
        self.sync_projections(&changes)
            .expect("a state that loaded before loads again");
        self.changes.merge(changes);
    }

    fn set_selection(&mut self, mut selection: Selection) {
        selection.sanitize(&self.doc);
        if selection != self.selection {
            self.selection = selection;
            self.changes.selection = true;
        }
    }

    fn push_history(&mut self, mut t: Transaction) {
        t.serial = self.next_serial;
        self.next_serial += 1;
        self.undo.push(t);
        if self.undo.len() > HISTORY_LIMIT {
            let dropped = self.undo.remove(0);
            // A state saved before the dropped transaction ran can no longer
            // be reached by undoing.
            if self.saved.is_some_and(|s| s < dropped.serial) {
                self.saved = None;
            }
        }
        self.redo.clear();
        self.changes.history = true;
    }

    /// Brings every projection up to date with `changes`; creates and drops
    /// projections as artboards come and go.
    fn sync_projections(&mut self, changes: &ChangeSet) -> Result<(), LoadError> {
        let doc = &self.doc;
        self.projections
            .retain(|k, _| doc.artboards.get(*k).is_some_and(|a| a.attached));
        for (key, _) in doc.artboards() {
            match self.projections.get_mut(&key) {
                Some(p) => {
                    p.sync(doc, changes)?;
                }
                None => {
                    let p = Projection::build(doc, key, None, 0.0)?;
                    self.projections.insert(key, p);
                }
            }
        }
        Ok(())
    }
}

/// Applies the inverses of `ops`, newest first.
fn undo_ops(doc: &mut Document, ops: &Ops, changes: &mut ChangeSet) {
    for op in ops.backward.iter().rev() {
        doc.apply(op.clone(), changes);
    }
}

/// Applies `forward` again and returns the ops with fresh inverses.
fn redo_ops(doc: &mut Document, forward: &[Op], changes: &mut ChangeSet) -> Ops {
    let backward = forward
        .iter()
        .map(|op| doc.apply(op.clone(), changes))
        .collect();
    Ops {
        forward: forward.to_vec(),
        backward,
    }
}
