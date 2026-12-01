//! The immutable artboard template, shared by every instance of a loaded file.

use crate::{Color, CubicBezier, animation::Animation};

pub use animate_format::{FillRule, LoopMode, StrokeCap, StrokeJoin};

/// Index of a node in its artboard. Nodes are stored in pre-order, so a
/// parent's index is always lower than its children's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

impl NodeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A node property that keyframes can animate, usable as an index into
/// [`Nodes::props`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeProp {
    X,
    Y,
    /// Degrees.
    Rotation,
    ScaleX,
    ScaleY,
    OriginX,
    OriginY,
    Opacity,
}

impl NodeProp {
    pub const COUNT: usize = 8;
}

/// One artboard of a loaded file.
#[derive(Clone, Debug)]
pub struct Artboard {
    pub id: String,
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub background: Option<Color>,
    pub nodes: Nodes,
    /// All paints of all shapes. Each node's paints are a contiguous range,
    /// see [`Nodes::paints`].
    pub paints: Vec<Paint>,
    /// All gradient stops. Each gradient's stops are a contiguous range.
    pub stops: Vec<GradientStop>,
    /// Unique easing curves used by keyframes, see [`crate::Ease::Cubic`].
    pub curves: Vec<CubicBezier>,
    pub animations: Vec<Animation>,
}

impl Artboard {
    pub fn animation_index(&self, name: &str) -> Option<usize> {
        self.animations.iter().position(|a| a.name == name)
    }

    pub fn node_index(&self, id: &str) -> Option<NodeId> {
        self.nodes
            .ids
            .iter()
            .position(|n| n == id)
            .map(|i| NodeId(i as u32))
    }
}

/// Nodes as struct-of-arrays, in strict pre-order (paint order).
#[derive(Clone, Debug, Default)]
pub struct Nodes {
    pub ids: Vec<String>,
    pub parent: Vec<Option<NodeId>>,
    /// Exclusive end of each node's subtree: node `i`'s descendants are
    /// `i + 1..subtree_end[i]`.
    pub subtree_end: Vec<u32>,
    pub shape: Vec<Shape>,
    /// Clip shapes are not painted. Their fill area clips their later
    /// siblings (and those siblings' subtrees) up to the end of their
    /// parent's subtree; several clips intersect.
    pub clip: Vec<bool>,
    pub paints: Vec<PaintRange>,
    /// Base (unanimated) property values, indexed `props[NodeProp as usize][node]`.
    pub props: [Vec<f32>; NodeProp::COUNT],
}

impl Nodes {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Exclusive end of the range a clip node at `node` applies to: its
    /// parent's subtree end, or the end of the artboard for a root node.
    pub fn clip_end(&self, node: NodeId) -> u32 {
        match self.parent[node.index()] {
            Some(parent) => self.subtree_end[parent.index()],
            None => self.len() as u32,
        }
    }
}

/// Node geometry, in local coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Group,
    /// Centered on the local origin.
    Rect {
        w: f32,
        h: f32,
        r: f32,
    },
    /// Centered on the local origin.
    Ellipse {
        w: f32,
        h: f32,
    },
    /// One or more contours sharing one fill rule (holes are contours too).
    Path {
        contours: Vec<Contour>,
        fill_rule: FillRule,
    },
}

/// A run of path vertices, optionally closed.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub vertices: Vec<Vertex>,
    pub closed: bool,
}

/// A path vertex. Handles are relative to the vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub in_handle: Option<[f32; 2]>,
    pub out_handle: Option<[f32; 2]>,
}

/// A node's paints: fills are `start..start + fills`, strokes follow them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaintRange {
    pub start: u32,
    pub fills: u32,
    pub strokes: u32,
}

impl PaintRange {
    pub fn fills(self) -> std::ops::Range<usize> {
        let start = self.start as usize;
        start..start + self.fills as usize
    }

    pub fn strokes(self) -> std::ops::Range<usize> {
        let start = self.start as usize + self.fills as usize;
        start..start + self.strokes as usize
    }
}

/// A fill, or a stroke when `stroke` is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub kind: PaintKind,
    pub stroke: Option<StrokeStyle>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaintKind {
    Solid(Color),
    /// Coordinates in the shape's local space.
    Linear {
        start: [f32; 2],
        end: [f32; 2],
        stops: StopRange,
    },
    /// Coordinates in the shape's local space.
    Radial {
        center: [f32; 2],
        radius: f32,
        stops: StopRange,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: StrokeCap,
    pub join: StrokeJoin,
    pub miter_limit: f32,
}

/// A gradient's stops in [`Artboard::stops`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopRange {
    pub start: u32,
    pub len: u32,
}

impl StopRange {
    pub fn range(self) -> std::ops::Range<usize> {
        let start = self.start as usize;
        start..start + self.len as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}
