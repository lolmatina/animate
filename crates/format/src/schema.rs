//! Serde types for the current format version.
//!
//! JSON keys are camelCase. Unknown keys are ignored. Most fields are
//! optional here; the `animate-core` loader decides which ones a node type
//! requires.
//!
//! With the `editor` feature, the types also implement `Serialize` (writing
//! the same JSON they read, without default values) and carry the editor's
//! extension objects, stored under the reserved key `"editor"`. The runtime
//! never enables the feature and ignores the key like any unknown key.

use std::fmt;

#[cfg(feature = "editor")]
use serde::Serialize;
use serde::{
    Deserialize, Deserializer,
    de::{self, IgnoredAny, Visitor},
};

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct File {
    pub version: u32,
    pub artboards: Vec<Artboard>,
    #[cfg(feature = "editor")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<crate::editor::FileEditor>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct Artboard {
    pub id: String,
    pub name: String,
    pub width: f32,
    pub height: f32,
    /// `#RRGGBB` or `#RRGGBBAA`. No background (transparent) when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Strict pre-order: every node is followed directly by its whole subtree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animations: Vec<Animation>,
    #[cfg(feature = "editor")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<crate::editor::ArtboardEditor>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: NodeType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(default, skip_serializing_if = "Transform::is_identity")]
    pub transform: Transform,
    /// A shape with `clip` set is not painted. Its fill area clips its later
    /// siblings (and their subtrees) up to the end of its parent's subtree.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clip: bool,

    // rect, ellipse
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<f32>,
    // rect
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<f32>,
    // path
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contours: Option<Vec<Contour>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rule: Option<FillRule>,
    /// Removed keys, only read so the loader can point to `contours`.
    #[serde(default, skip_serializing)]
    pub vertices: Option<IgnoredAny>,
    #[serde(default, skip_serializing)]
    pub closed: Option<IgnoredAny>,

    // rect, ellipse, path
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<Paint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<Paint>,

    #[cfg(feature = "editor")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<crate::editor::NodeEditor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub enum NodeType {
    Group,
    Rect,
    Ellipse,
    Path,
}

/// Local transform: `T(x, y) · R(rotation) · S(scaleX, scaleY) · T(-originX, -originY)`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(default, rename_all = "camelCase")]
pub struct Transform {
    #[serde(skip_serializing_if = "is_zero")]
    pub x: f32,
    #[serde(skip_serializing_if = "is_zero")]
    pub y: f32,
    /// Degrees, clockwise on screen (y-down).
    #[serde(skip_serializing_if = "is_zero")]
    pub rotation: f32,
    #[serde(skip_serializing_if = "is_one")]
    pub scale_x: f32,
    #[serde(skip_serializing_if = "is_one")]
    pub scale_y: f32,
    #[serde(skip_serializing_if = "is_zero")]
    pub origin_x: f32,
    #[serde(skip_serializing_if = "is_zero")]
    pub origin_y: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            origin_x: 0.0,
            origin_y: 0.0,
        }
    }
}

impl Transform {
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }
}

/// One contour of a path: a run of vertices, optionally closed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct Contour {
    #[serde(default, skip_serializing_if = "is_false")]
    pub closed: bool,
    pub vertices: Vec<Vertex>,
}

/// A path vertex. Handles are relative to the vertex position.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    #[serde(default, rename = "in", skip_serializing_if = "Option::is_none")]
    pub in_handle: Option<[f32; 2]>,
    #[serde(default, rename = "out", skip_serializing_if = "Option::is_none")]
    pub out_handle: Option<[f32; 2]>,
    #[cfg(feature = "editor")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<crate::editor::VertexEditor>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub enum FillRule {
    #[default]
    Nonzero,
    Evenodd,
}

/// A fill, or a stroke when it appears in `strokes` (then `width`, `cap`,
/// `join` and `miterLimit` apply).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Paint {
    #[serde(rename = "type")]
    pub kind: PaintType,
    // solid
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    // linear
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<[f32; 2]>,
    // radial
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f32>,
    // linear, radial
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<GradientStop>,
    // strokes only
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<StrokeCap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<StrokeJoin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub miter_limit: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub enum PaintType {
    Solid,
    Linear,
    Radial,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct GradientStop {
    pub offset: f32,
    pub color: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub enum StrokeCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub enum StrokeJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct Animation {
    pub id: String,
    pub name: String,
    /// Seconds.
    pub duration: f32,
    /// Only used by the editor for snapping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f32>,
    #[serde(default, rename = "loop")]
    pub loop_mode: LoopMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
#[serde(rename_all = "camelCase")]
pub enum LoopMode {
    #[default]
    OneShot,
    Loop,
    PingPong,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct Track {
    /// Node ID.
    pub node: String,
    /// Property path, for example `x`, `opacity`, `fills.0.color`.
    pub prop: String,
    pub keys: Vec<Key>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "editor", derive(Serialize))]
pub struct Key {
    /// Seconds.
    pub t: f32,
    pub v: KeyValue,
    /// Easing of the segment that starts at this key. Linear when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<Ease>,
}

/// A number or a color string.
///
/// `KeyValue` and [`Ease`] implement `Deserialize` by hand: a derived
/// `#[serde(untagged)]` enum buffers every value through serde's generic
/// `Content` type, which costs a lot of wasm size.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyValue {
    Number(f32),
    /// `#RRGGBB` or `#RRGGBBAA`.
    Color(String),
}

/// `"hold"`, `"linear"` or `[x1, y1, x2, y2]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Named(EaseName),
    /// CSS-style `cubic-bezier(x1, y1, x2, y2)`, normalized to the segment.
    Cubic([f32; 4]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EaseName {
    Hold,
    Linear,
}

// `skip_serializing_if` helpers.
#[cfg(feature = "editor")]
fn is_false(v: &bool) -> bool {
    !*v
}

#[cfg(feature = "editor")]
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

#[cfg(feature = "editor")]
fn is_one(v: &f32) -> bool {
    *v == 1.0
}

impl<'de> Deserialize<'de> for KeyValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyValueVisitor;

        impl Visitor<'_> for KeyValueVisitor {
            type Value = KeyValue;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a number or a color string")
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<KeyValue, E> {
                Ok(KeyValue::Number(v as f32))
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<KeyValue, E> {
                Ok(KeyValue::Number(v as f32))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<KeyValue, E> {
                Ok(KeyValue::Number(v as f32))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<KeyValue, E> {
                Ok(KeyValue::Color(v.to_owned()))
            }
        }

        deserializer.deserialize_any(KeyValueVisitor)
    }
}

impl<'de> Deserialize<'de> for Ease {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct EaseVisitor;

        impl<'de> Visitor<'de> for EaseVisitor {
            type Value = Ease;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("\"hold\", \"linear\" or [x1, y1, x2, y2]")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Ease, E> {
                match v {
                    "hold" => Ok(Ease::Named(EaseName::Hold)),
                    "linear" => Ok(Ease::Named(EaseName::Linear)),
                    _ => Err(E::invalid_value(de::Unexpected::Str(v), &self)),
                }
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Ease, A::Error> {
                let mut points = [0.0; 4];
                for (i, point) in points.iter_mut().enumerate() {
                    *point = seq
                        .next_element()?
                        .ok_or_else(|| de::Error::invalid_length(i, &self))?;
                }
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(5, &self));
                }
                Ok(Ease::Cubic(points))
            }
        }

        deserializer.deserialize_any(EaseVisitor)
    }
}

#[cfg(feature = "editor")]
impl Serialize for KeyValue {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Number(n) => serializer.serialize_f32(*n),
            Self::Color(c) => serializer.serialize_str(c),
        }
    }
}

#[cfg(feature = "editor")]
impl Serialize for Ease {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Named(EaseName::Hold) => serializer.serialize_str("hold"),
            Self::Named(EaseName::Linear) => serializer.serialize_str("linear"),
            Self::Cubic(points) => points.serialize(serializer),
        }
    }
}
