//! The editor's document: artboards, nodes and animations in slot maps,
//! referenced by stable keys that survive reorders, deletes and undo.
//!
//! Nothing is ever removed from the maps. Deleting detaches an item from
//! its parent (`attached = false`) and undo attaches it again, so keys held
//! by tracks, selection and history stay valid. Detached items are not part
//! of the document: they are never saved, exported or projected.

use std::fmt;

use animate_core::{Color, Mat2D, StrokeStyle};
pub use animate_format::editor::{Axis, Guide, HandleMode, View};
pub use animate_format::{FillRule, LoopMode, Transform};
use slotmap::{SlotMap, new_key_type};

new_key_type! {
    pub struct ArtboardKey;
    pub struct NodeKey;
    pub struct AnimationKey;
}

/// Identifies one keyframe for the document's lifetime, even when it moves
/// in time or between undo steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyId(pub u64);

/// An 8-bit straight-alpha color: the file's precision, so colors round-trip
/// exactly.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba8(pub [u8; 4]);

impl Rgba8 {
    pub const BLACK: Self = Self([0, 0, 0, 255]);

    pub fn from_hex(s: &str) -> Option<Self> {
        let c = Color::from_hex(s)?;
        Some(Self::from_color(c))
    }

    pub fn from_color(c: Color) -> Self {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self([q(c.r), q(c.g), q(c.b), q(c.a)])
    }

    pub fn to_color(self) -> Color {
        let [r, g, b, a] = self.0.map(|v| f32::from(v) / 255.0);
        Color::rgba(r, g, b, a)
    }

    /// `#RRGGBB`, or `#RRGGBBAA` when not opaque.
    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.0;
        if a == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }
}

impl fmt::Debug for Rgba8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Editor state saved with the project but not part of the drawing. Not
/// undoable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileMeta {
    pub view: Option<View>,
    pub active_artboard: Option<ArtboardKey>,
    pub active_animation: Option<AnimationKey>,
    /// Groups expanded in the layers panel (the file's node-level
    /// `editor.expanded`).
    pub expanded: std::collections::BTreeSet<NodeKey>,
}

#[derive(Clone, Debug, Default)]
pub struct Document {
    pub(crate) artboards: SlotMap<ArtboardKey, Artboard>,
    /// Attached artboards in file order.
    pub(crate) artboard_order: Vec<ArtboardKey>,
    pub(crate) nodes: SlotMap<NodeKey, Node>,
    pub(crate) animations: SlotMap<AnimationKey, Animation>,
    pub(crate) next_key_id: u64,
    pub meta: FileMeta,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArtboardData {
    /// Unique among the file's artboards.
    pub id: String,
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub background: Option<Rgba8>,
    /// Top-left corner on the infinite canvas.
    pub position: [f32; 2],
    pub guides: Vec<Guide>,
}

#[derive(Clone, Debug)]
pub struct Artboard {
    pub data: ArtboardData,
    /// Root nodes in paint order.
    pub children: Vec<NodeKey>,
    /// Attached animations in file order.
    pub animations: Vec<AnimationKey>,
    pub attached: bool,
}

/// Everything about a node except where it sits in the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeData {
    /// Unique among the artboard's nodes and animations.
    pub id: String,
    pub name: Option<String>,
    pub geometry: Geometry,
    pub transform: Transform,
    pub opacity: f32,
    /// Only shapes clip; see `animate_core::Nodes::clip`.
    pub clip: bool,
    pub fills: Vec<Paint>,
    /// Each has `stroke` set.
    pub strokes: Vec<Paint>,
    /// Not drawn in the editor and left out of export.
    pub hidden: bool,
    pub locked: bool,
}

impl NodeData {
    /// A node of the given geometry with default values and no paints.
    pub fn new(id: impl Into<String>, geometry: Geometry) -> Self {
        Self {
            id: id.into(),
            name: None,
            geometry,
            transform: Transform::default(),
            opacity: 1.0,
            clip: false,
            fills: Vec::new(),
            strokes: Vec::new(),
            hidden: false,
            locked: false,
        }
    }

    pub fn is_group(&self) -> bool {
        self.geometry == Geometry::Group
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub data: NodeData,
    pub artboard: ArtboardKey,
    pub parent: Option<NodeKey>,
    /// Children in paint order (groups only).
    pub children: Vec<NodeKey>,
    pub attached: bool,
}

/// Node geometry in local coordinates (rects and ellipses are centered).
#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    Group,
    Rect {
        w: f32,
        h: f32,
        r: f32,
    },
    Ellipse {
        w: f32,
        h: f32,
    },
    Path {
        contours: Vec<Contour>,
        fill_rule: FillRule,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub closed: bool,
    pub vertices: Vec<Vertex>,
}

/// A vertex of a path by contour and position in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VertexRef {
    pub contour: usize,
    pub index: usize,
}

impl VertexRef {
    pub fn new(contour: usize, index: usize) -> Self {
        Self { contour, index }
    }
}

/// A node's local matrix from its base transform.
pub fn transform_matrix(t: &Transform) -> Mat2D {
    Mat2D::compose(
        t.x,
        t.y,
        t.rotation.to_radians(),
        t.scale_x,
        t.scale_y,
        t.origin_x,
        t.origin_y,
    )
}

/// A path vertex; handles are relative to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub in_handle: Option<[f32; 2]>,
    pub out_handle: Option<[f32; 2]>,
    pub mode: HandleMode,
}

impl Vertex {
    pub fn at(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            in_handle: None,
            out_handle: None,
            mode: HandleMode::Corner,
        }
    }
}

/// A fill, or a stroke when `stroke` is set.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub kind: PaintKind,
    pub stroke: Option<StrokeStyle>,
}

impl Paint {
    pub fn solid(color: Rgba8) -> Self {
        Self {
            kind: PaintKind::Solid(color),
            stroke: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaintKind {
    Solid(Rgba8),
    /// Coordinates in the shape's local space.
    Linear {
        start: [f32; 2],
        end: [f32; 2],
        stops: Vec<Stop>,
    },
    Radial {
        center: [f32; 2],
        radius: f32,
        stops: Vec<Stop>,
    },
}

impl PaintKind {
    pub fn stops(&self) -> &[Stop] {
        match self {
            Self::Solid(_) => &[],
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => stops,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub offset: f32,
    pub color: Rgba8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimationData {
    /// Unique among the artboard's nodes and animations.
    pub id: String,
    pub name: String,
    /// Seconds.
    pub duration: f32,
    pub fps: Option<f32>,
    pub loop_mode: LoopMode,
}

#[derive(Clone, Debug)]
pub struct Animation {
    pub data: AnimationData,
    pub artboard: ArtboardKey,
    pub tracks: Vec<Track>,
    pub attached: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub node: NodeKey,
    pub prop: PropPath,
    /// Sorted by time.
    pub keys: Vec<Key>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub id: KeyId,
    /// Seconds.
    pub t: f32,
    pub v: KeyValue,
    /// Easing of the segment that starts at this key.
    pub ease: Ease,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyValue {
    Number(f32),
    Color(Rgba8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Ease {
    #[default]
    Linear,
    Hold,
    /// CSS-style `cubic-bezier(x1, y1, x2, y2)`; `x1`, `x2` in `0..=1`.
    Cubic([f32; 4]),
}

/// An animatable property (the file's `prop` paths).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PropPath {
    X,
    Y,
    Rotation,
    ScaleX,
    ScaleY,
    OriginX,
    OriginY,
    Opacity,
    /// `fills.N.color` / `strokes.N.color` (solid paints).
    Color(PaintRef),
    /// `strokes.N.width`.
    StrokeWidth(u32),
    /// `fills.N.stops.M.color`.
    StopColor(PaintRef, u32),
    /// `fills.N.stops.M.offset`.
    StopOffset(PaintRef, u32),
}

/// A node's fill or stroke by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PaintRef {
    Fill(u32),
    Stroke(u32),
}

impl PropPath {
    /// Takes color values (otherwise numbers).
    pub fn is_color(self) -> bool {
        matches!(self, Self::Color(_) | Self::StopColor(..))
    }

    pub fn parse(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split('.').collect();
        let paint = |list: &str, index: &str| {
            let i = index.parse().ok()?;
            match list {
                "fills" => Some(PaintRef::Fill(i)),
                "strokes" => Some(PaintRef::Stroke(i)),
                _ => None,
            }
        };
        Some(match parts.as_slice() {
            ["x"] => Self::X,
            ["y"] => Self::Y,
            ["rotation"] => Self::Rotation,
            ["scaleX"] => Self::ScaleX,
            ["scaleY"] => Self::ScaleY,
            ["originX"] => Self::OriginX,
            ["originY"] => Self::OriginY,
            ["opacity"] => Self::Opacity,
            [list, i, "color"] => Self::Color(paint(list, i)?),
            ["strokes", i, "width"] => Self::StrokeWidth(i.parse().ok()?),
            [list, i, "stops", s, "color"] => Self::StopColor(paint(list, i)?, s.parse().ok()?),
            [list, i, "stops", s, "offset"] => Self::StopOffset(paint(list, i)?, s.parse().ok()?),
            _ => return None,
        })
    }
}

impl fmt::Display for PaintRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fill(i) => write!(f, "fills.{i}"),
            Self::Stroke(i) => write!(f, "strokes.{i}"),
        }
    }
}

impl fmt::Display for PropPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::X => f.write_str("x"),
            Self::Y => f.write_str("y"),
            Self::Rotation => f.write_str("rotation"),
            Self::ScaleX => f.write_str("scaleX"),
            Self::ScaleY => f.write_str("scaleY"),
            Self::OriginX => f.write_str("originX"),
            Self::OriginY => f.write_str("originY"),
            Self::Opacity => f.write_str("opacity"),
            Self::Color(p) => write!(f, "{p}.color"),
            Self::StrokeWidth(i) => write!(f, "strokes.{i}.width"),
            Self::StopColor(p, s) => write!(f, "{p}.stops.{s}.color"),
            Self::StopOffset(p, s) => write!(f, "{p}.stops.{s}.offset"),
        }
    }
}

impl Document {
    /// Attached artboards in file order.
    pub fn artboards(&self) -> impl Iterator<Item = (ArtboardKey, &Artboard)> {
        self.artboard_order.iter().map(|&k| (k, &self.artboards[k]))
    }

    pub fn artboard(&self, key: ArtboardKey) -> Option<&Artboard> {
        self.artboards.get(key)
    }

    pub fn node(&self, key: NodeKey) -> Option<&Node> {
        self.nodes.get(key)
    }

    pub fn animation(&self, key: AnimationKey) -> Option<&Animation> {
        self.animations.get(key)
    }

    /// True when the node and all its ancestors are attached, inside an
    /// attached artboard.
    pub fn is_live_node(&self, key: NodeKey) -> bool {
        let mut current = Some(key);
        while let Some(k) = current {
            let Some(node) = self.nodes.get(k) else {
                return false;
            };
            if !node.attached {
                return false;
            }
            current = node.parent;
            if current.is_none() {
                return self
                    .artboards
                    .get(node.artboard)
                    .is_some_and(|a| a.attached);
            }
        }
        false
    }

    pub fn is_live_animation(&self, key: AnimationKey) -> bool {
        self.animations.get(key).is_some_and(|a| {
            a.attached && self.artboards.get(a.artboard).is_some_and(|ab| ab.attached)
        })
    }

    /// The children list a node sits in (its parent's, or its artboard's).
    pub(crate) fn siblings(&self, artboard: ArtboardKey, parent: Option<NodeKey>) -> &[NodeKey] {
        match parent {
            Some(p) => &self.nodes[p].children,
            None => &self.artboards[artboard].children,
        }
    }

    /// The artboard's attached nodes in pre-order (paint order).
    pub fn preorder(&self, artboard: ArtboardKey) -> Vec<NodeKey> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeKey> = self.artboards[artboard]
            .children
            .iter()
            .rev()
            .copied()
            .collect();
        while let Some(key) = stack.pop() {
            out.push(key);
            stack.extend(self.nodes[key].children.iter().rev());
        }
        out
    }

    /// A node's matrix to its artboard's space, from base values (what
    /// Design mode shows).
    pub fn world_matrix(&self, key: NodeKey) -> Mat2D {
        let mut m = Mat2D::IDENTITY;
        let mut current = Some(key);
        while let Some(k) = current {
            let node = &self.nodes[k];
            m = transform_matrix(&node.data.transform) * m;
            current = node.parent;
        }
        m
    }

    /// The matrix of the space a node's transform lives in (its parent's
    /// world matrix, or identity at the root).
    pub fn parent_matrix(&self, key: NodeKey) -> Mat2D {
        self.nodes[key]
            .parent
            .map_or(Mat2D::IDENTITY, |p| self.world_matrix(p))
    }

    /// Keys of the node and all its descendants.
    pub fn subtree(&self, key: NodeKey) -> Vec<NodeKey> {
        let mut out = vec![key];
        let mut i = 0;
        while i < out.len() {
            out.extend(self.nodes[out[i]].children.iter().copied());
            i += 1;
        }
        out
    }

    pub(crate) fn new_key_id(&mut self) -> KeyId {
        self.next_key_id += 1;
        KeyId(self.next_key_id)
    }

    /// An ID not used by any node or animation of the artboard: `prefix`
    /// followed by a base-36 number.
    pub fn unused_id(&self, artboard: ArtboardKey, prefix: &str) -> String {
        let used: std::collections::HashSet<&str> = self
            .preorder(artboard)
            .iter()
            .map(|&n| self.nodes[n].data.id.as_str())
            .chain(
                self.artboards[artboard]
                    .animations
                    .iter()
                    .map(|&a| self.animations[a].data.id.as_str()),
            )
            .collect();
        (1u64..)
            .map(|n| format!("{prefix}{}", base36(n)))
            .find(|id| !used.contains(id.as_str()))
            .expect("some id is free")
    }

    /// The IDs used by the artboard's nodes and animations, for inserting
    /// many nodes without a scan per node.
    pub(crate) fn id_pool(&self, artboard: ArtboardKey) -> IdPool {
        let used = self
            .preorder(artboard)
            .iter()
            .map(|&n| self.nodes[n].data.id.clone())
            .chain(
                self.artboards[artboard]
                    .animations
                    .iter()
                    .map(|&a| self.animations[a].data.id.clone()),
            )
            .collect();
        IdPool { used, next: 0 }
    }

    /// An artboard ID not used by another attached artboard.
    pub fn unused_artboard_id(&self) -> String {
        (1u64..)
            .map(|n| format!("ab{}", base36(n)))
            .find(|id| self.artboards().all(|(_, a)| a.data.id != *id))
            .expect("some id is free")
    }
}

/// An artboard's taken IDs while nodes are inserted (paste, import).
pub(crate) struct IdPool {
    used: std::collections::HashSet<String>,
    next: u64,
}

impl IdPool {
    /// `id` when it is free, else the first free `n…` ID (as
    /// [`Document::unused_id`] picks); taken from now on either way.
    pub fn claim(&mut self, id: &str) -> String {
        if !id.is_empty() && self.used.insert(id.to_owned()) {
            return id.to_owned();
        }
        loop {
            self.next += 1;
            let candidate = format!("n{}", base36(self.next));
            if self.used.insert(candidate.clone()) {
                return candidate;
            }
        }
    }
}

fn base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prop_paths_round_trip() {
        for s in [
            "x",
            "opacity",
            "fills.0.color",
            "strokes.2.color",
            "strokes.1.width",
            "fills.3.stops.1.color",
            "strokes.0.stops.2.offset",
        ] {
            assert_eq!(PropPath::parse(s).unwrap().to_string(), s);
        }
        for bad in ["fills.0.width", "fills.x.color", "w", "strokes.0.stops.1"] {
            assert_eq!(PropPath::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn colors_round_trip_through_hex() {
        for hex in ["#4F46E5", "#3B82F680", "#00000000"] {
            assert_eq!(Rgba8::from_hex(hex).unwrap().to_hex(), hex);
        }
        assert_eq!(Rgba8::from_hex("#4f46e5ff").unwrap().to_hex(), "#4F46E5");
    }

    #[test]
    fn base36_ids() {
        assert_eq!(base36(1), "1");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
    }
}
