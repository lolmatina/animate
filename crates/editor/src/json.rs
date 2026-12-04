//! The JSON boundary between the editor and its host UI
//! (`docs/design/phase-2-editor.md` §3, "Milestone 3 status").
//!
//! Panels send commands as one JSON array per call; each array is one
//! transaction (one undo step). Queries return JSON for what a panel shows.
//! Document keys cross the boundary as opaque decimal strings
//! (`slotmap::KeyData::as_ffi`), which survive ID edits, undo and deletes.

use animate_format as f;
use serde::{Deserialize, Deserializer, Serialize};
use slotmap::{Key, KeyData};

use crate::{
    ChangeSet, EditError, Selection, Tx, Workspace,
    editor::invalid,
    io,
    keying::{SAME_TIME, animatable_props},
    model::*,
    workspace::animate::new_animation_data,
};

type Result<T, E = EditError> = std::result::Result<T, E>;

/// A key as the host sees it.
pub fn key_string(key: impl Key) -> String {
    key.data().as_ffi().to_string()
}

fn parse_key<K: Key + From<KeyData>>(s: &str) -> Result<K> {
    match s.parse::<u64>() {
        Ok(v) => Ok(K::from(KeyData::from_ffi(v))),
        Err(_) => invalid(format!("invalid key {s:?}")),
    }
}

/// Missing: `None` (unchanged); `null`: `Some(None)` (cleared).
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// One edit from a panel.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    SetNode {
        node: String,
        patch: NodePatch,
    },
    DeleteNodes {
        nodes: Vec<String>,
    },
    /// Moves a node to `index` among `parent`'s children (`null`: the
    /// artboard's root nodes), in the same artboard.
    MoveNode {
        node: String,
        #[serde(default)]
        parent: Option<String>,
        index: usize,
    },
    SetArtboard {
        artboard: String,
        patch: ArtboardPatch,
    },
    /// Adds an artboard (defaults: 400 x 300, white, right of the others)
    /// and selects it.
    AddArtboard {
        #[serde(default)]
        patch: ArtboardPatch,
    },
    DeleteArtboard {
        artboard: String,
    },
    /// Replaces the selection: nodes, or an artboard as a whole.
    Select {
        #[serde(default)]
        nodes: Vec<String>,
        #[serde(default)]
        artboard: Option<String>,
    },
    /// Groups the nodes and selects the group.
    Group {
        nodes: Vec<String>,
    },
    /// Ungroups the groups among the nodes and selects their children.
    Ungroup {
        nodes: Vec<String>,
    },
    /// Several nodes: grouped with the bottom-most as the clip. One shape:
    /// clips its later siblings.
    MakeClip {
        nodes: Vec<String>,
    },
    /// Turns off the clip of clip shapes, or of the clip starting a group.
    ReleaseClip {
        nodes: Vec<String>,
    },
    /// Release when the nodes hold a clip, else make one.
    ToggleClip {
        nodes: Vec<String>,
    },
    /// Rects and ellipses become paths with the same curves.
    ConvertToPath {
        nodes: Vec<String>,
    },
    /// Sets the handle mode of path vertices (`[contour, index]` pairs).
    SetVertexMode {
        node: String,
        vertices: Vec<[usize; 2]>,
        mode: HandleMode,
    },
    /// Moves a path vertex (path space).
    SetVertex {
        node: String,
        contour: usize,
        index: usize,
        x: f32,
        y: f32,
    },
    /// Adds an animation ("Animation N", 1 s, 60 fps, loop, unless the
    /// patch says otherwise). In Animate mode it becomes the shown one.
    AddAnimation {
        artboard: String,
        #[serde(default)]
        patch: AnimationPatch,
    },
    SetAnimation {
        animation: String,
        patch: AnimationPatch,
    },
    DeleteAnimation {
        animation: String,
    },
    /// Adds a key with the shown value at the playhead, or removes the key
    /// there (Animate mode).
    ToggleKey {
        node: String,
        prop: String,
    },
    DeleteKeys {
        keys: Vec<String>,
    },
    /// Sets the ease of the segments starting at the keys: `"linear"`,
    /// `"hold"` or `[x1, y1, x2, y2]`.
    SetEase {
        keys: Vec<String>,
        ease: f::Ease,
    },
    /// Replaces the key selection (the node selection stays). Not an undo
    /// step alone.
    SelectKeys {
        keys: Vec<String>,
    },
    /// The key panel: moves keys that share a time to `frame` (of the
    /// animation's fps) and/or sets their value (a number, or a hex color
    /// for color tracks).
    SetKeys {
        keys: Vec<String>,
        animation: String,
        #[serde(default)]
        frame: Option<f32>,
        #[serde(default)]
        value: Option<KeyValuePatch>,
    },
}

/// A key value from a panel: a number, or a color as hex.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum KeyValuePatch {
    Number(f32),
    Color(String),
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnimationPatch {
    pub name: Option<String>,
    /// Seconds.
    pub duration: Option<f32>,
    pub fps: Option<f32>,
    #[serde(rename = "loop")]
    pub loop_mode: Option<LoopMode>,
}

impl Command {
    fn label(&self) -> &'static str {
        match self {
            Self::SetNode { .. } => "Edit",
            Self::DeleteNodes { .. } => "Delete",
            Self::MoveNode { .. } => "Move layer",
            Self::SetArtboard { .. } => "Edit artboard",
            Self::AddArtboard { .. } => "Add artboard",
            Self::DeleteArtboard { .. } => "Delete artboard",
            Self::Select { .. } => "Select",
            Self::Group { .. } => "Group",
            Self::Ungroup { .. } => "Ungroup",
            Self::MakeClip { .. } => "Make clip",
            Self::ReleaseClip { .. } => "Release clip",
            Self::ToggleClip { .. } => "Clip",
            Self::ConvertToPath { .. } => "Convert to path",
            Self::SetVertexMode { .. } => "Change point",
            Self::SetVertex { .. } => "Move point",
            Self::AddAnimation { .. } => "New animation",
            Self::SetAnimation { .. } => "Edit animation",
            Self::DeleteAnimation { .. } => "Delete animation",
            Self::ToggleKey { .. } => "Toggle key",
            Self::DeleteKeys { .. } => "Delete keys",
            Self::SetEase { .. } => "Change interpolation",
            Self::SelectKeys { .. } => "Select keys",
            Self::SetKeys { .. } => "Edit keys",
        }
    }
}

/// An animation key from the host, if well-formed.
pub fn parse_animation_key(s: &str) -> Option<AnimationKey> {
    parse_key(s).ok()
}

/// A key ID as the host sees it.
pub fn key_id_string(id: KeyId) -> String {
    id.0.to_string()
}

fn parse_key_id(s: &str) -> Result<KeyId> {
    s.parse()
        .map(KeyId)
        .or_else(|_| invalid(format!("invalid key id {s:?}")))
}

fn parse_key_ids(keys: &[String]) -> Result<Vec<KeyId>> {
    keys.iter().map(|k| parse_key_id(k)).collect()
}

pub(crate) fn ease_from_format(ease: &f::Ease) -> Ease {
    match ease {
        f::Ease::Named(f::EaseName::Linear) => Ease::Linear,
        f::Ease::Named(f::EaseName::Hold) => Ease::Hold,
        f::Ease::Cubic(p) => Ease::Cubic(*p),
    }
}

fn ease_to_format(ease: Ease) -> f::Ease {
    match ease {
        Ease::Linear => f::Ease::Named(f::EaseName::Linear),
        Ease::Hold => f::Ease::Named(f::EaseName::Hold),
        Ease::Cubic(p) => f::Ease::Cubic(p),
    }
}

/// An ease preset (`animate_editor::easing::PRESETS`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EasePresetInfo {
    name: &'static str,
    label: &'static str,
    group: &'static str,
    family: Option<&'static str>,
    ease: f::Ease,
}

/// Every ease preset in menu order, as JSON.
pub fn ease_presets_json() -> String {
    let list: Vec<EasePresetInfo> = crate::easing::PRESETS
        .iter()
        .map(|p| EasePresetInfo {
            name: p.name,
            label: p.label,
            group: p.group,
            family: p.family,
            ease: ease_to_format(p.ease),
        })
        .collect();
    to_json(&list)
}

/// The ease of the selected keys, for the interpolation panel.
/// A selected key with its animation, layer and property.
type FoundKey = (AnimationKey, NodeKey, PropPath, crate::model::Key);

/// The selected keys, for the inspector's key panel.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyInfo {
    keys: usize,
    /// The animation the keys are in (key string), for `setKeys`.
    animation: Option<String>,
    /// Their common frame (in the animation's fps); `null` when mixed.
    frame: Option<f32>,
    /// `"number"`, `"color"` or `"mixed"` (both kinds).
    kind: &'static str,
    /// Their common value (a number, or a hex color); `null` when mixed.
    value: Option<serde_json::Value>,
    /// The property, when all keys are on the same one ("X", "Fill color").
    prop: Option<String>,
    /// Its path ("x", "opacity", "fills.0.color"), for units.
    path: Option<String>,
    /// The layer, when all keys are on the same one.
    layer: Option<KeyLayer>,
}

/// A key panel's layer: what the layers panel labels it with.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyLayer {
    name: Option<String>,
    #[serde(rename = "type")]
    kind: &'static str,
    id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyEaseInfo {
    /// Selected keys.
    keys: usize,
    /// Selected keys that start a segment (not the last of their track).
    segments: usize,
    /// The segments' common ease; `null` when none or mixed.
    ease: Option<f::Ease>,
    mixed: bool,
    /// The preset equal to the common ease.
    preset: Option<&'static str>,
}

/// A curve the graph shows (the Curves panel's legend).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CurveTrackInfo {
    node: String,
    prop: String,
    /// The property's label ("X").
    label: String,
    /// The layer's name, type and ID, for the host's label.
    name: Option<String>,
    #[serde(rename = "type")]
    kind: &'static str,
    id: String,
    /// `curve-x`, `curve-y` or `curve`.
    role: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CurveTracksInfo {
    tracks: Vec<CurveTrackInfo>,
    /// Color tracks among the chosen ones (they have no curve).
    colors: usize,
}

fn patched_animation(data: &AnimationData, patch: &AnimationPatch) -> AnimationData {
    let mut out = data.clone();
    if let Some(name) = &patch.name {
        out.name.clone_from(name);
    }
    out.duration = patch.duration.unwrap_or(out.duration);
    out.fps = patch.fps.or(out.fps);
    out.loop_mode = patch.loop_mode.unwrap_or(out.loop_mode);
    out
}

/// Node fields to change; missing fields stay. Paints are in the file's
/// paint form.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodePatch {
    /// `null` or `""` clears the name.
    #[serde(default, deserialize_with = "nullable")]
    pub name: Option<Option<String>>,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub rotation: Option<f32>,
    pub scale_x: Option<f32>,
    pub scale_y: Option<f32>,
    pub origin_x: Option<f32>,
    pub origin_y: Option<f32>,
    pub opacity: Option<f32>,
    /// Rects and ellipses.
    pub w: Option<f32>,
    pub h: Option<f32>,
    /// Rects.
    pub r: Option<f32>,
    pub fills: Option<Vec<f::Paint>>,
    pub strokes: Option<Vec<f::Paint>>,
    pub hidden: Option<bool>,
    pub locked: Option<bool>,
    /// Paths.
    pub fill_rule: Option<FillRule>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtboardPatch {
    pub name: Option<String>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// `null` makes the artboard transparent.
    #[serde(default, deserialize_with = "nullable")]
    pub background: Option<Option<String>>,
    pub x: Option<f32>,
    pub y: Option<f32>,
    /// The artboard's guides (artboard coordinates).
    pub guides: Option<Vec<Guide>>,
}

/// Parses a command array.
pub fn parse_commands(json: &str) -> Result<Vec<Command>> {
    serde_json::from_str(json).or_else(|e| invalid(format!("bad commands: {e}")))
}

fn patched_node(data: &NodeData, patch: &NodePatch) -> Result<NodeData> {
    let mut out = data.clone();
    if let Some(name) = &patch.name {
        out.name = name.clone().filter(|n| !n.is_empty());
    }
    let t = &mut out.transform;
    for (field, value) in [
        (&mut t.x, patch.x),
        (&mut t.y, patch.y),
        (&mut t.rotation, patch.rotation),
        (&mut t.scale_x, patch.scale_x),
        (&mut t.scale_y, patch.scale_y),
        (&mut t.origin_x, patch.origin_x),
        (&mut t.origin_y, patch.origin_y),
        (&mut out.opacity, patch.opacity),
    ] {
        if let Some(v) = value {
            *field = v;
        }
    }
    match &mut out.geometry {
        Geometry::Rect { w, h, r } => {
            *w = patch.w.unwrap_or(*w);
            *h = patch.h.unwrap_or(*h);
            *r = patch.r.unwrap_or(*r);
        }
        Geometry::Ellipse { w, h } => {
            *w = patch.w.unwrap_or(*w);
            *h = patch.h.unwrap_or(*h);
            if patch.r.is_some() {
                return invalid("only rects have a corner radius");
            }
        }
        Geometry::Group | Geometry::Path { .. } => {
            if patch.w.is_some() || patch.h.is_some() || patch.r.is_some() {
                return invalid("only rects and ellipses have w, h and r");
            }
        }
    }
    if let Some(rule) = patch.fill_rule {
        match &mut out.geometry {
            Geometry::Path { fill_rule, .. } => *fill_rule = rule,
            _ => return invalid("only paths have a fill rule"),
        }
    }
    let paints = |list: &[f::Paint], stroke: bool| {
        list.iter()
            .map(|p| io::paint_from_format(p, stroke))
            .collect::<Result<Vec<_>, _>>()
            .map_err(EditError::Invalid)
    };
    if let Some(fills) = &patch.fills {
        out.fills = paints(fills, false)?;
    }
    if let Some(strokes) = &patch.strokes {
        out.strokes = paints(strokes, true)?;
    }
    out.hidden = patch.hidden.unwrap_or(out.hidden);
    out.locked = patch.locked.unwrap_or(out.locked);
    Ok(out)
}

fn patched_artboard(data: &ArtboardData, patch: &ArtboardPatch) -> Result<ArtboardData> {
    let mut out = data.clone();
    if let Some(name) = &patch.name {
        out.name.clone_from(name);
    }
    out.width = patch.width.unwrap_or(out.width);
    out.height = patch.height.unwrap_or(out.height);
    if let Some(background) = &patch.background {
        out.background = match background {
            None => None,
            Some(hex) => match Rgba8::from_hex(hex) {
                Some(c) => Some(c),
                None => return invalid(format!("invalid color {hex:?}")),
            },
        };
    }
    out.position[0] = patch.x.unwrap_or(out.position[0]);
    out.position[1] = patch.y.unwrap_or(out.position[1]);
    if let Some(guides) = &patch.guides {
        out.guides.clone_from(guides);
    }
    Ok(out)
}

/// Runs one command inside a transaction.
pub fn run(tx: &mut Tx, command: &Command) -> Result<()> {
    match command {
        Command::SetNode { node, patch } => {
            let key: NodeKey = parse_key(node)?;
            // In Animate mode the patch applies to the values at the playhead.
            let current = tx.shown(key)?;
            let data = patched_node(&current, patch)?;
            tx.set_node(key, data)
        }
        Command::DeleteNodes { nodes } => {
            let keys = nodes
                .iter()
                .map(|n| parse_key(n))
                .collect::<Result<Vec<NodeKey>>>()?;
            tx.delete_nodes(&keys)?;
            tx.selection.nodes.retain(|n| !keys.contains(n));
            Ok(())
        }
        Command::MoveNode {
            node,
            parent,
            index,
        } => {
            let parent = parent.as_deref().map(parse_key).transpose()?;
            tx.move_node(parse_key(node)?, parent, *index)
        }
        Command::SetArtboard { artboard, patch } => {
            let key: ArtboardKey = parse_key(artboard)?;
            let Some(current) = tx.doc().artboard(key).filter(|a| a.attached) else {
                return invalid("no such artboard");
            };
            let data = patched_artboard(&current.data, patch)?;
            tx.set_artboard(key, data)
        }
        Command::AddArtboard { patch } => {
            let doc = tx.doc();
            let [x, y] = io::next_artboard_position(doc);
            let n = doc.artboards().count() + 1;
            let defaults = ArtboardData {
                id: String::new(),
                name: format!("Artboard {n}"),
                width: 400.0,
                height: 300.0,
                background: Some(Rgba8([0xFF, 0xFF, 0xFF, 0xFF])),
                position: [x, y],
                guides: Vec::new(),
            };
            let data = patched_artboard(&defaults, patch)?;
            let key = tx.add_artboard(data)?;
            tx.selection = Selection {
                artboard: Some(key),
                ..Selection::default()
            };
            Ok(())
        }
        Command::DeleteArtboard { artboard } => tx.delete_artboard(parse_key(artboard)?),
        Command::Select { nodes, artboard } => {
            tx.selection = Selection {
                nodes: nodes.iter().map(|n| parse_key(n)).collect::<Result<_>>()?,
                artboard: artboard.as_deref().map(parse_key).transpose()?,
                ..Selection::default()
            };
            Ok(())
        }
        Command::Group { nodes } => tx.group(&parse_keys(nodes)?).map(drop),
        Command::Ungroup { nodes } => tx.ungroup(&parse_keys(nodes)?).map(drop),
        Command::MakeClip { nodes } => tx.make_clip(&parse_keys(nodes)?),
        Command::ReleaseClip { nodes } => tx.release_clip(&parse_keys(nodes)?),
        Command::ToggleClip { nodes } => tx.toggle_clip(&parse_keys(nodes)?),
        Command::ConvertToPath { nodes } => tx.convert_to_path(&parse_keys(nodes)?),
        Command::SetVertexMode {
            node,
            vertices,
            mode,
        } => {
            let refs: Vec<VertexRef> = vertices
                .iter()
                .map(|&[c, i]| VertexRef::new(c, i))
                .collect();
            tx.set_vertex_mode(parse_key(node)?, &refs, *mode)
        }
        Command::SetVertex {
            node,
            contour,
            index,
            x,
            y,
        } => {
            if !(x.is_finite() && y.is_finite()) {
                return invalid("vertex is out of range");
            }
            tx.set_vertex_position(parse_key(node)?, VertexRef::new(*contour, *index), [*x, *y])
        }
        Command::AddAnimation { artboard, patch } => {
            let artboard: ArtboardKey = parse_key(artboard)?;
            tx.live_artboard(artboard)?;
            let defaults = new_animation_data(tx.doc(), artboard);
            tx.add_animation(artboard, patched_animation(&defaults, patch))
                .map(drop)
        }
        Command::SetAnimation { animation, patch } => {
            let key: AnimationKey = parse_key(animation)?;
            let Some(current) = tx
                .doc()
                .animation(key)
                .filter(|_| tx.doc().is_live_animation(key))
            else {
                return invalid("no such animation");
            };
            let data = patched_animation(&current.data, patch);
            tx.set_animation(key, data)
        }
        Command::DeleteAnimation { animation } => tx.delete_animation(parse_key(animation)?),
        Command::ToggleKey { node, prop } => {
            let Some(prop) = PropPath::parse(prop) else {
                return invalid(format!("cannot animate '{prop}'"));
            };
            let added = tx.toggle_key(parse_key(node)?, prop)?;
            tx.selection.keys = added.into_iter().collect();
            Ok(())
        }
        Command::DeleteKeys { keys } => {
            let ids = parse_key_ids(keys)?;
            tx.delete_keys(&ids)?;
            tx.selection.keys.retain(|k| !ids.contains(k));
            Ok(())
        }
        Command::SetEase { keys, ease } => {
            tx.set_ease(&parse_key_ids(keys)?, ease_from_format(ease))
        }
        Command::SelectKeys { keys } => {
            tx.selection.keys = parse_key_ids(keys)?;
            Ok(())
        }
        Command::SetKeys {
            keys,
            animation,
            frame,
            value,
        } => {
            let ids = parse_key_ids(keys)?;
            if let Some(value) = value {
                let v = match value {
                    KeyValuePatch::Number(n) => KeyValue::Number(*n),
                    KeyValuePatch::Color(hex) => match Rgba8::from_hex(hex) {
                        Some(c) => KeyValue::Color(c),
                        None => return invalid(format!("invalid color {hex:?}")),
                    },
                };
                tx.set_key_value(&ids, v)?;
            }
            if let Some(frame) = frame {
                let key: AnimationKey = parse_key(animation)?;
                let Some(data) = tx.doc().animation(key).map(|a| a.data.clone()) else {
                    return invalid("no such animation");
                };
                let fps = data.fps.unwrap_or(crate::DEFAULT_FPS);
                tx.set_keys_time(&ids, frame / fps, Some(fps))?;
            }
            Ok(())
        }
    }
}

fn parse_keys(nodes: &[String]) -> Result<Vec<NodeKey>> {
    nodes.iter().map(|n| parse_key(n)).collect()
}

// ---- Queries ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtboardInfo {
    key: String,
    id: String,
    name: String,
    width: f32,
    height: f32,
    background: Option<String>,
    x: f32,
    y: f32,
    /// The artboard the timeline and new shapes use.
    active: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Layer {
    key: String,
    id: String,
    name: Option<String>,
    #[serde(rename = "type")]
    kind: &'static str,
    hidden: bool,
    locked: bool,
    expanded: bool,
    clip: bool,
    children: Vec<Layer>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NodeInfo {
    key: String,
    artboard: String,
    parent: Option<String>,
    id: String,
    name: Option<String>,
    #[serde(rename = "type")]
    kind: &'static str,
    x: f32,
    y: f32,
    rotation: f32,
    scale_x: f32,
    scale_y: f32,
    origin_x: f32,
    origin_y: f32,
    opacity: f32,
    w: Option<f32>,
    h: Option<f32>,
    r: Option<f32>,
    fills: Vec<f::Paint>,
    /// With every stroke setting written out.
    strokes: Vec<f::Paint>,
    hidden: bool,
    locked: bool,
    clip: bool,
    /// A group whose first child is a clip.
    clip_group: bool,
    /// Paths only.
    fill_rule: Option<FillRule>,
    /// Animate mode: per animated property path, `"key"` (a key at the
    /// playhead) or `"track"` (animated, no key here).
    key_state: std::collections::BTreeMap<String, &'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AnimationInfo {
    key: String,
    id: String,
    name: String,
    duration: f32,
    fps: Option<f32>,
    #[serde(rename = "loop")]
    loop_mode: LoopMode,
}

/// A row of the timeline's track list.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TimelineRowInfo {
    node: String,
    /// The track's property path; `null` on a layer row.
    prop: Option<String>,
    /// The property's label ("Fill 1 color"); the layer's name otherwise.
    label: Option<String>,
    /// Layer rows: its type and ID, for the host's label.
    #[serde(rename = "type")]
    kind: &'static str,
    id: String,
    /// Layer rows: its track rows are shown.
    expanded: bool,
    /// The layer is selected.
    selected: bool,
    /// Track rows: a key at the playhead.
    key_here: bool,
    /// Track rows: picked for the curve editor.
    track_selected: bool,
    /// Track rows: shown in the curve editor.
    graph: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AnimateInfo {
    /// Animate mode is on.
    on: bool,
    /// The active artboard (the timeline's).
    artboard: Option<String>,
    /// The shown animation.
    animation: Option<String>,
    /// Seconds.
    time: f32,
    fps: f32,
    duration: f32,
    #[serde(rename = "loop")]
    loop_mode: Option<LoopMode>,
    playing: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SelectionInfo {
    nodes: Vec<String>,
    artboard: Option<String>,
    active_artboard: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryInfo {
    can_undo: bool,
    can_redo: bool,
    undo_label: Option<String>,
    redo_label: Option<String>,
    dirty: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ViewInfo {
    x: f32,
    y: f32,
    zoom: f32,
    tool: &'static str,
    /// Path edit mode is on.
    editing: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VertexInfo {
    contour: usize,
    index: usize,
    x: f32,
    y: f32,
    mode: HandleMode,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PathSelectionInfo {
    node: String,
    editing: bool,
    /// The selected vertices (path edit mode).
    vertices: Vec<VertexInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtboardLabel {
    key: String,
    name: String,
    /// Screen rectangle (CSS px).
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    selected: bool,
}

/// What changed since the host last asked (design doc §3).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangesInfo {
    /// Artboards added, removed or reordered.
    artboard_list: bool,
    /// Artboards whose own data changed.
    artboards: Vec<String>,
    /// Artboards whose node tree changed.
    structure: Vec<String>,
    /// Nodes whose data changed.
    nodes: Vec<String>,
    animations: Vec<String>,
    selection: bool,
    /// Undo/redo availability, labels or dirty state.
    history: bool,
    document: bool,
    /// Camera or tool.
    view: bool,
    /// The playhead was set, or playback started or stopped.
    time: bool,
    /// Design/Animate mode or the shown animation.
    mode: bool,
    /// The timeline's rows or view.
    timeline: bool,
    /// A refused edit's message, once.
    status: Option<String>,
}

fn kind(g: &Geometry) -> &'static str {
    match g {
        Geometry::Group => "group",
        Geometry::Rect { .. } => "rect",
        Geometry::Ellipse { .. } => "ellipse",
        Geometry::Path { .. } => "path",
    }
}

fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("plain data serializes")
}

impl Workspace {
    /// Runs a JSON command array as one undo step. On error nothing
    /// changes, and the message is also left in the status.
    pub fn apply_json(&mut self, commands: &str, label: Option<&str>) -> Result<()> {
        let result = self.apply_commands(commands, label);
        self.report(result.clone());
        self.collect();
        result
    }

    fn apply_commands(&mut self, commands: &str, label: Option<&str>) -> Result<()> {
        let commands = parse_commands(commands)?;
        let Some(first) = commands.first() else {
            return Ok(());
        };
        let label = label.unwrap_or(first.label()).to_owned();
        self.apply(&label, |tx| commands.iter().try_for_each(|c| run(tx, c)))?;
        // A new animation becomes the shown one in Animate mode.
        let added = commands.iter().rev().find_map(|c| match c {
            Command::AddAnimation { artboard, .. } => parse_key::<ArtboardKey>(artboard).ok(),
            _ => None,
        });
        if let Some(artboard) = added.filter(|_| self.is_animate()) {
            self.collect();
            let newest = self
                .editor
                .doc()
                .artboard(artboard)
                .and_then(|a| a.animations.last().copied());
            if let Some(a) = newest {
                self.choose_animation(a);
            }
        }
        Ok(())
    }

    /// Replaces the panel gesture's edit with a JSON command array.
    pub fn update_gesture_json(&mut self, commands: &str) -> Result<()> {
        let result = parse_commands(commands).and_then(|commands| {
            self.update_gesture(|tx| commands.iter().try_for_each(|c| run(tx, c)))
                .map(drop)
        });
        self.report(result.clone());
        self.collect();
        result
    }

    /// Expands or collapses a layer (not an undo step). Unknown keys are
    /// ignored.
    pub fn set_expanded_json(&mut self, node: &str, expanded: bool) {
        if let Ok(key) = parse_key::<NodeKey>(node) {
            self.editor.set_expanded(key, expanded);
        }
    }

    /// Every artboard, in file order.
    pub fn artboards_json(&self) -> String {
        let doc = self.editor.doc();
        let active = doc.meta.active_artboard;
        let list: Vec<ArtboardInfo> = doc
            .artboards()
            .map(|(k, a)| ArtboardInfo {
                key: key_string(k),
                id: a.data.id.clone(),
                name: a.data.name.clone(),
                width: a.data.width,
                height: a.data.height,
                background: a.data.background.map(Rgba8::to_hex),
                x: a.data.position[0],
                y: a.data.position[1],
                active: active == Some(k),
            })
            .collect();
        to_json(&list)
    }

    /// An artboard's node tree, top-level nodes first, in paint order
    /// (bottom first). `null` for an unknown artboard.
    pub fn layers_json(&self, artboard: &str) -> String {
        let doc = self.editor.doc();
        let Ok(key) = parse_key::<ArtboardKey>(artboard) else {
            return "null".into();
        };
        let Some(a) = doc.artboard(key).filter(|a| a.attached) else {
            return "null".into();
        };
        fn layer(doc: &Document, key: NodeKey) -> Layer {
            let node = doc.node(key).expect("attached");
            Layer {
                key: key_string(key),
                id: node.data.id.clone(),
                name: node.data.name.clone(),
                kind: kind(&node.data.geometry),
                hidden: node.data.hidden,
                locked: node.data.locked,
                expanded: doc.meta.expanded.contains(&key),
                clip: node.data.clip,
                children: node.children.iter().map(|&c| layer(doc, c)).collect(),
            }
        }
        let layers: Vec<Layer> = a.children.iter().map(|&c| layer(doc, c)).collect();
        to_json(&layers)
    }

    /// A node's values, as the inspector shows them. `null` for an unknown
    /// node.
    pub fn node_json(&self, node: &str) -> String {
        let doc = self.editor.doc();
        let Ok(key) = parse_key::<NodeKey>(node) else {
            return "null".into();
        };
        if !doc.is_live_node(key) {
            return "null".into();
        }
        let node = doc.node(key).expect("live");
        // In Animate mode: the values at the playhead.
        let shown = self.editor.shown_data(key);
        let d = &shown;
        let mut key_state = std::collections::BTreeMap::new();
        if let Some(animation) = self.animation() {
            let time = self.time();
            for prop in animatable_props(d) {
                if let Some(keys) = doc.track_keys(animation, key, prop) {
                    let here = keys.iter().any(|k| (k.t - time).abs() < SAME_TIME);
                    key_state.insert(prop.to_string(), if here { "key" } else { "track" });
                }
            }
        }
        let (w, h, r) = match d.geometry {
            Geometry::Rect { w, h, r } => (Some(w), Some(h), Some(r)),
            Geometry::Ellipse { w, h } => (Some(w), Some(h), None),
            _ => (None, None, None),
        };
        let t = &d.transform;
        let info = NodeInfo {
            key: key_string(key),
            artboard: key_string(node.artboard),
            parent: node.parent.map(key_string),
            id: d.id.clone(),
            name: d.name.clone(),
            kind: kind(&d.geometry),
            x: t.x,
            y: t.y,
            rotation: t.rotation,
            scale_x: t.scale_x,
            scale_y: t.scale_y,
            origin_x: t.origin_x,
            origin_y: t.origin_y,
            opacity: d.opacity,
            w,
            h,
            r,
            fills: d.fills.iter().map(io::paint_to_format).collect(),
            strokes: d
                .strokes
                .iter()
                .map(|p| {
                    let mut out = io::paint_to_format(p);
                    let s = p.stroke.expect("strokes have settings");
                    out.width = Some(s.width);
                    out.cap = Some(s.cap);
                    out.join = Some(s.join);
                    out.miter_limit = Some(s.miter_limit);
                    out
                })
                .collect(),
            hidden: d.hidden,
            locked: d.locked,
            clip: d.clip,
            clip_group: node
                .children
                .first()
                .and_then(|&c| doc.node(c))
                .is_some_and(|c| c.data.clip),
            fill_rule: match &d.geometry {
                Geometry::Path { fill_rule, .. } => Some(*fill_rule),
                _ => None,
            },
            key_state,
        };
        to_json(&info)
    }

    pub fn selection_json(&self) -> String {
        let selection = self.editor.selection();
        to_json(&SelectionInfo {
            nodes: selection.nodes.iter().copied().map(key_string).collect(),
            artboard: selection.artboard.map(key_string),
            active_artboard: self.editor.doc().meta.active_artboard.map(key_string),
        })
    }

    pub fn history_json(&self) -> String {
        let e = &self.editor;
        to_json(&HistoryInfo {
            can_undo: e.can_undo(),
            can_redo: e.can_redo(),
            undo_label: e.undo_label().map(str::to_owned),
            redo_label: e.redo_label().map(str::to_owned),
            dirty: e.is_dirty(),
        })
    }

    pub fn view_json(&self) -> String {
        to_json(&ViewInfo {
            x: self.camera.x,
            y: self.camera.y,
            zoom: self.camera.zoom,
            tool: self.tool().name(),
            editing: self.editing_path().is_some(),
        })
    }

    /// The one selected path and its selected vertices; `null` unless one
    /// path is selected.
    pub fn path_selection_json(&self) -> String {
        let selection = self.editor.selection();
        let [node] = selection.nodes[..] else {
            return "null".into();
        };
        let Some(Geometry::Path { contours, .. }) = self
            .editor
            .doc()
            .node(node)
            .filter(|_| self.editor.doc().is_live_node(node))
            .map(|n| &n.data.geometry)
        else {
            return "null".into();
        };
        let vertices = selection
            .vertices
            .iter()
            .map(|r| {
                let v = contours[r.contour].vertices[r.index];
                VertexInfo {
                    contour: r.contour,
                    index: r.index,
                    x: v.x,
                    y: v.y,
                    mode: v.mode,
                }
            })
            .collect();
        to_json(&PathSelectionInfo {
            node: key_string(node),
            editing: self.editing_path() == Some(node),
            vertices,
        })
    }

    /// Artboards' screen rectangles and names, for the labels above them.
    pub fn artboard_labels_json(&self) -> String {
        let doc = self.editor.doc();
        let selected = self.editor.selection().artboard;
        let labels: Vec<ArtboardLabel> = self
            .artboard_screen_rects()
            .into_iter()
            .map(|(k, r)| ArtboardLabel {
                key: key_string(k),
                name: doc
                    .artboard(k)
                    .map(|a| a.data.name.clone())
                    .unwrap_or_default(),
                x: r.min[0],
                y: r.min[1],
                width: r.width(),
                height: r.height(),
                selected: selected == Some(k),
            })
            .collect();
        to_json(&labels)
    }

    /// Everything that changed since the last call, as JSON.
    pub fn take_changes_json(&mut self) -> String {
        let (changes, view) = self.take_changes();
        let status = self.take_status();
        let ChangeSet {
            artboard_list,
            artboards,
            mut structure,
            nodes,
            animations,
            expanded,
            selection,
            history,
            document,
            time,
            mode,
            timeline,
            ..
        } = changes;
        // For the host, expansion is a change of the layer tree.
        structure.extend(expanded);
        to_json(&ChangesInfo {
            artboard_list,
            artboards: artboards.into_iter().map(key_string).collect(),
            structure: structure.into_iter().map(key_string).collect(),
            nodes: nodes.into_iter().map(key_string).collect(),
            animations: animations.into_iter().map(key_string).collect(),
            selection,
            history,
            document,
            view,
            time,
            mode,
            timeline,
            status,
        })
    }

    /// An artboard's animations, in file order. `[]` for an unknown artboard.
    pub fn animations_json(&self, artboard: &str) -> String {
        let doc = self.editor.doc();
        let list: Vec<AnimationInfo> = parse_key::<ArtboardKey>(artboard)
            .ok()
            .and_then(|k| doc.artboard(k).filter(|a| a.attached))
            .map(|a| {
                a.animations
                    .iter()
                    .map(|&k| {
                        let d = &doc.animations[k].data;
                        AnimationInfo {
                            key: key_string(k),
                            id: d.id.clone(),
                            name: d.name.clone(),
                            duration: d.duration,
                            fps: d.fps,
                            loop_mode: d.loop_mode,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        to_json(&list)
    }

    /// Mode, shown animation, playhead and playback.
    pub fn animate_json(&self) -> String {
        let doc = self.editor.doc();
        let animation = self.animation();
        to_json(&AnimateInfo {
            on: self.is_animate(),
            artboard: doc.meta.active_artboard.map(key_string),
            animation: animation.map(key_string),
            time: self.time(),
            fps: self.fps(),
            duration: self.duration(),
            loop_mode: animation
                .and_then(|a| doc.animation(a))
                .map(|a| a.data.loop_mode),
            playing: self.is_playing(),
        })
    }

    /// The timeline's track list, in the order the lanes draw it.
    pub fn timeline_rows_json(&self) -> String {
        let doc = self.editor.doc();
        let selected = &self.editor.selection().nodes;
        let (graph, _) = self.curve_tracks();
        let rows: Vec<TimelineRowInfo> = self
            .timeline_rows()
            .into_iter()
            .map(|row| {
                let data = &doc.nodes[row.node].data;
                TimelineRowInfo {
                    node: key_string(row.node),
                    prop: row.prop.map(|p| p.to_string()),
                    label: match row.prop {
                        Some(p) => Some(p.label()),
                        None => data.name.clone(),
                    },
                    kind: kind(&data.geometry),
                    id: data.id.clone(),
                    expanded: self.is_timeline_expanded(row.node),
                    selected: selected.contains(&row.node),
                    key_here: row.prop.is_some_and(|p| self.key_here(row.node, p)),
                    track_selected: row
                        .prop
                        .is_some_and(|p| self.is_track_selected(row.node, p)),
                    graph: row.prop.is_some_and(|prop| {
                        graph.contains(&crate::CurveTrack {
                            node: row.node,
                            prop,
                        })
                    }),
                }
            })
            .collect();
        to_json(&rows)
    }

    /// Picks a track for the curve editor (`toggle`: Shift or Ctrl/Cmd).
    /// Unknown keys or paths are ignored.
    pub fn select_track_json(&mut self, node: &str, prop: &str, toggle: bool) {
        if let (Ok(node), Some(prop)) = (parse_key::<NodeKey>(node), PropPath::parse(prop)) {
            self.select_track(node, prop, toggle);
        }
    }

    /// Selects every key of a track. Unknown keys or paths are ignored.
    pub fn select_curve_keys_json(&mut self, node: &str, prop: &str) {
        if let (Ok(node), Some(prop)) = (parse_key::<NodeKey>(node), PropPath::parse(prop)) {
            self.select_curve_keys(node, prop);
        }
    }

    /// The curves the graph shows, for the Curves panel's legend.
    pub fn curve_tracks_json(&self) -> String {
        let doc = self.editor.doc();
        let (tracks, colors) = self.curve_tracks();
        to_json(&CurveTracksInfo {
            tracks: tracks
                .into_iter()
                .map(|t| {
                    let data = &doc.nodes[t.node].data;
                    CurveTrackInfo {
                        node: key_string(t.node),
                        prop: t.prop.to_string(),
                        label: t.prop.label(),
                        name: data.name.clone(),
                        kind: kind(&data.geometry),
                        id: data.id.clone(),
                        role: t.role().name(),
                    }
                })
                .collect(),
            colors,
        })
    }

    /// The selected keys' frame, value, property and layer (key panel).
    pub fn key_info_json(&self) -> String {
        let selected: std::collections::HashSet<KeyId> =
            self.editor.selection().keys.iter().copied().collect();
        let doc = self.editor.doc();
        let mut found: Vec<FoundKey> = Vec::new();
        for (_, artboard) in doc.artboards() {
            for &animation in &artboard.animations {
                for track in &doc.animations[animation].tracks {
                    for k in track.keys.iter().filter(|k| selected.contains(&k.id)) {
                        found.push((animation, track.node, track.prop, *k));
                    }
                }
            }
        }
        let common = |f: &dyn Fn(&FoundKey) -> String| {
            let first = found.first().map(f)?;
            found.iter().all(|x| f(x) == first).then_some(first)
        };
        let animation = found.first().map(|f| f.0);
        let fps = animation
            .and_then(|a| doc.animation(a))
            .and_then(|a| a.data.fps)
            .unwrap_or(crate::DEFAULT_FPS);
        let frame = found
            .first()
            .map(|f| f.3.t)
            .filter(|&t| {
                found
                    .iter()
                    .all(|f| (f.3.t - t).abs() < crate::keying::SAME_TIME)
            })
            .map(|t| (t * fps * 1000.0).round() / 1000.0);
        let numbers = found.iter().filter(|f| !f.2.is_color()).count();
        let value_kind = match (numbers, found.len() - numbers) {
            (_, 0) => "number",
            (0, _) => "color",
            _ => "mixed",
        };
        let value = common(&|f| match f.3.v {
            KeyValue::Number(n) => format!("n{n}"),
            KeyValue::Color(c) => c.to_hex(),
        })
        .and_then(|_| {
            found.first().map(|f| match f.3.v {
                KeyValue::Number(n) => serde_json::json!(n),
                KeyValue::Color(c) => serde_json::json!(c.to_hex()),
            })
        });
        to_json(&KeyInfo {
            keys: found.len(),
            animation: animation.map(key_string),
            frame,
            kind: value_kind,
            value,
            prop: common(&|f| f.2.label()),
            path: common(&|f| f.2.to_string()),
            layer: common(&|f| key_string(f.1)).and_then(|_| {
                let data = &doc.nodes[found.first()?.1].data;
                Some(KeyLayer {
                    name: data.name.clone(),
                    kind: kind(&data.geometry),
                    id: data.id.clone(),
                })
            }),
        })
    }

    /// The selected keys' ease (interpolation panel).
    pub fn key_ease_json(&self) -> String {
        let selected: std::collections::HashSet<KeyId> =
            self.editor.selection().keys.iter().copied().collect();
        let doc = self.editor.doc();
        let mut eases = Vec::new();
        let mut keys = 0;
        for (_, artboard) in doc.artboards() {
            for &animation in &artboard.animations {
                for track in &doc.animations[animation].tracks {
                    let last = track.keys.len().saturating_sub(1);
                    for (i, k) in track.keys.iter().enumerate() {
                        if selected.contains(&k.id) {
                            keys += 1;
                            if i < last {
                                eases.push(k.ease);
                            }
                        }
                    }
                }
            }
        }
        let common = eases
            .first()
            .copied()
            .filter(|&first| eases.iter().all(|&e| crate::easing::same_ease(e, first)));
        to_json(&KeyEaseInfo {
            keys,
            segments: eases.len(),
            ease: common.map(ease_to_format),
            mixed: !eases.is_empty() && common.is_none(),
            preset: common.and_then(crate::easing::preset_of).map(|p| p.name),
        })
    }

    /// Shows or hides a layer's track rows. Unknown keys are ignored.
    pub fn set_timeline_expanded_json(&mut self, node: &str, expanded: bool) {
        if let Ok(key) = parse_key::<NodeKey>(node) {
            self.set_timeline_expanded(key, expanded);
        }
    }

    /// The selected keys' IDs.
    pub fn selected_keys_json(&self) -> String {
        let keys: Vec<String> = self
            .editor
            .selection()
            .keys
            .iter()
            .map(|&k| key_id_string(k))
            .collect();
        to_json(&keys)
    }

    /// The import dialog's dry run: `SvgInfo`, or `{ "error": message }`.
    pub fn inspect_svg_json(&self, bytes: &[u8], name: &str) -> String {
        match self.inspect_svg(bytes, name) {
            Ok(info) => to_json(&info),
            Err(error) => to_json(&ImportError { error }),
        }
    }

    /// Imports an SVG (one undo step). `options`:
    /// `{ "target": "artboard", "artboard"?: key }` (the active artboard
    /// when left out), `{ "target": "new" }` or `{ "target": "point", "at":
    /// [x, y] }` (a drop, in CSS px on the canvas); `"paste": true` labels
    /// the step "Paste SVG". Returns `{ info, artboard, node, newArtboard }`
    /// or `{ "error": message }` (also left in the status).
    pub fn import_svg_json(&mut self, bytes: &[u8], name: &str, options: &str) -> String {
        let target = match import_target(options) {
            Ok(t) => t,
            Err(e) => {
                return to_json(&ImportError {
                    error: e.to_string(),
                });
            }
        };
        match self.import_svg(bytes, name, target.0, target.1) {
            Ok(r) => to_json(&ImportResult {
                info: r.info,
                artboard: key_string(r.artboard),
                node: key_string(r.node),
                new_artboard: r.new_artboard,
            }),
            Err(error) => to_json(&ImportError { error }),
        }
    }
}

#[derive(Serialize)]
struct ImportError {
    error: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportResult {
    info: crate::svg::SvgInfo,
    artboard: String,
    node: String,
    new_artboard: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportOptions {
    target: String,
    #[serde(default)]
    artboard: Option<String>,
    #[serde(default)]
    at: Option<[f32; 2]>,
    #[serde(default)]
    paste: bool,
}

fn import_target(options: &str) -> Result<(crate::svg::SvgTarget, bool)> {
    use crate::svg::SvgTarget;
    let o: ImportOptions =
        serde_json::from_str(options).map_err(|e| EditError::Invalid(e.to_string()))?;
    let target = match (o.target.as_str(), o.at) {
        ("artboard", _) => SvgTarget::Artboard(o.artboard.as_deref().map(parse_key).transpose()?),
        ("new", _) => SvgTarget::New,
        ("point", Some(at)) => SvgTarget::At(at),
        ("point", None) => return invalid("a point target needs `at`"),
        (other, _) => return invalid(format!("unknown import target '{other}'")),
    };
    Ok((target, o.paste))
}
