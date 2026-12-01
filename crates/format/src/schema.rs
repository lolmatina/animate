//! Serde types for the current format version.
//!
//! JSON keys are camelCase. Unknown keys are ignored. Most fields are
//! optional here; the `animate-core` loader decides which ones a node type
//! requires.

use std::fmt;

use serde::{
    Deserialize, Deserializer,
    de::{self, Visitor},
};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct File {
    pub version: u32,
    pub artboards: Vec<Artboard>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Artboard {
    pub id: String,
    pub name: String,
    pub width: f32,
    pub height: f32,
    /// `#RRGGBB` or `#RRGGBBAA`. No background (transparent) when absent.
    #[serde(default)]
    pub background: Option<String>,
    /// Strict pre-order: every node is followed directly by its whole subtree.
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub animations: Vec<Animation>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: NodeType,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub opacity: Option<f32>,
    #[serde(default)]
    pub transform: Transform,

    // rect, ellipse
    #[serde(default)]
    pub w: Option<f32>,
    #[serde(default)]
    pub h: Option<f32>,
    // rect
    #[serde(default)]
    pub r: Option<f32>,
    // path
    #[serde(default)]
    pub vertices: Option<Vec<Vertex>>,
    #[serde(default)]
    pub closed: Option<bool>,
    #[serde(default)]
    pub fill_rule: Option<FillRule>,

    // rect, ellipse, path
    #[serde(default)]
    pub fills: Vec<Paint>,
    #[serde(default)]
    pub strokes: Vec<Paint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeType {
    Group,
    Rect,
    Ellipse,
    Path,
}

/// Local transform: `T(x, y) · R(rotation) · S(scaleX, scaleY) · T(-originX, -originY)`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Transform {
    pub x: f32,
    pub y: f32,
    /// Degrees, clockwise on screen (y-down).
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub origin_x: f32,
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

/// A path vertex. Handles are relative to the vertex position.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    #[serde(default, rename = "in")]
    pub in_handle: Option<[f32; 2]>,
    #[serde(default, rename = "out")]
    pub out_handle: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FillRule {
    #[default]
    Nonzero,
    Evenodd,
}

/// A fill, or a stroke when it appears in `strokes` (then `width`, `cap`,
/// `join` and `miterLimit` apply).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paint {
    #[serde(rename = "type")]
    pub kind: PaintType,
    // solid
    #[serde(default)]
    pub color: Option<String>,
    // linear
    #[serde(default)]
    pub start: Option<[f32; 2]>,
    #[serde(default)]
    pub end: Option<[f32; 2]>,
    // radial
    #[serde(default)]
    pub center: Option<[f32; 2]>,
    #[serde(default)]
    pub radius: Option<f32>,
    // linear, radial
    #[serde(default)]
    pub stops: Vec<GradientStop>,
    // strokes only
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub cap: Option<StrokeCap>,
    #[serde(default)]
    pub join: Option<StrokeJoin>,
    #[serde(default)]
    pub miter_limit: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaintType {
    Solid,
    Linear,
    Radial,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GradientStop {
    pub offset: f32,
    pub color: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StrokeCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StrokeJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Animation {
    pub id: String,
    pub name: String,
    /// Seconds.
    pub duration: f32,
    /// Only used by the editor for snapping.
    #[serde(default)]
    pub fps: Option<f32>,
    #[serde(default, rename = "loop")]
    pub loop_mode: LoopMode,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopMode {
    #[default]
    OneShot,
    Loop,
    PingPong,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Track {
    /// Node ID.
    pub node: String,
    /// Property path, for example `x`, `opacity`, `fills.0.color`.
    pub prop: String,
    pub keys: Vec<Key>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Key {
    /// Seconds.
    pub t: f32,
    pub v: KeyValue,
    /// Easing of the segment that starts at this key. Linear when absent.
    #[serde(default)]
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
