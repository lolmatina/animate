//! Editor extension objects, stored under the reserved key `"editor"` at file,
//! artboard, node and vertex level (`docs/design/phase-2-editor.md` §6.5).
//!
//! Only the editor reads and writes them; the runtime ignores the key. Every
//! field is optional with a default, and unknown fields are ignored, so the
//! editor can add fields without a format version bump.

use serde::{Deserialize, Serialize};

/// File-level editor state.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileEditor {
    /// The camera on the infinite canvas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<View>,
    /// ID of the artboard the timeline follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_artboard: Option<String>,
    /// ID of the selected animation of the active artboard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_animation: Option<String>,
}

/// Camera: the canvas point shown at the viewport's top-left corner, and the
/// zoom (device-independent pixels per artboard unit).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

/// Artboard-level editor state.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ArtboardEditor {
    /// Position of the artboard's top-left corner on the infinite canvas.
    pub x: f32,
    pub y: f32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<Guide>,
}

/// A guide line in artboard coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Guide {
    pub axis: Axis,
    /// The guide's x (for a vertical guide) or y (horizontal).
    pub position: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Axis {
    /// A vertical guide at some x.
    X,
    /// A horizontal guide at some y.
    Y,
}

/// Node-level editor state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct NodeEditor {
    /// Not drawn in the editor and left out of export.
    #[serde(skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Not selectable on the canvas.
    #[serde(skip_serializing_if = "is_false")]
    pub locked: bool,
    /// Expanded in the layers panel (groups).
    #[serde(skip_serializing_if = "is_false")]
    pub expanded: bool,
}

/// Vertex-level editor state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct VertexEditor {
    pub mode: HandleMode,
}

/// How a vertex's two handles move together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HandleMode {
    /// A sharp corner: dragging the vertex out creates no handles.
    #[default]
    Corner,
    /// Opposite directions, same length.
    Mirrored,
    /// Opposite directions, independent lengths.
    Asymmetric,
    /// Fully independent.
    Detached,
}

fn is_false(v: &bool) -> bool {
    !*v
}
