//! Turns a parsed file into validated runtime templates.

use std::{collections::HashMap, fmt, rc::Rc};

use animate_format as f;

use crate::{
    Animation, Artboard, Color, Contour, CubicBezier, Ease, GradientStop, NodeId, NodeProp, Nodes,
    Paint, PaintKind, PaintRange, Shape, StopRange, StrokeStyle, Target, Track, TrackValues,
    Vertex,
};

/// The deepest clip nesting a file may use. Renderers add one level for the
/// artboard bounds; the WebGL2 backend supports 127.
pub const MAX_CLIP_DEPTH: u32 = 64;

/// A loaded file: its artboards, ready to instantiate.
#[derive(Clone, Debug)]
pub struct Document {
    pub artboards: Vec<Rc<Artboard>>,
}

impl Document {
    pub fn artboard(&self, name: &str) -> Option<&Rc<Artboard>> {
        self.artboards.iter().find(|a| a.name == name)
    }
}

/// Why a file could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Not a well-formed file of a supported version.
    Format(f::FormatError),
    /// Well-formed, but semantically invalid. The message names the artboard,
    /// node or animation at fault.
    Invalid(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(err) => err.fmt(f),
            Self::Invalid(message) => write!(f, "invalid file: {message}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<f::FormatError> for LoadError {
    fn from(err: f::FormatError) -> Self {
        Self::Format(err)
    }
}

/// Parses and validates a JSON file.
pub fn load_json(json: &str) -> Result<Document, LoadError> {
    load(&f::parse_json(json)?)
}

/// Validates a parsed file and builds its templates.
pub fn load(file: &f::File) -> Result<Document, LoadError> {
    let mut seen = HashMap::new();
    let mut artboards = Vec::with_capacity(file.artboards.len());
    for def in &file.artboards {
        if seen.insert(def.id.as_str(), ()).is_some() {
            return Err(LoadError::Invalid(format!(
                "duplicate artboard id '{}'",
                def.id
            )));
        }
        let artboard = ArtboardBuilder::default()
            .build(def)
            .map_err(|message| LoadError::Invalid(format!("artboard '{}': {message}", def.id)))?;
        artboards.push(Rc::new(artboard));
    }
    Ok(Document { artboards })
}

type Result<T, E = String> = std::result::Result<T, E>;

#[derive(Default)]
struct ArtboardBuilder {
    paints: Vec<Paint>,
    stops: Vec<GradientStop>,
    curves: Vec<CubicBezier>,
}

impl ArtboardBuilder {
    fn build(mut self, def: &f::Artboard) -> Result<Artboard> {
        let width = non_negative(def.width, "width")?;
        let height = non_negative(def.height, "height")?;
        let background = def
            .background
            .as_deref()
            .map(|c| color(c, "background"))
            .transpose()?;

        let mut ids: HashMap<&str, IdKind> = HashMap::new();
        let nodes = self.nodes(&def.nodes, &mut ids)?;

        let mut animations = Vec::with_capacity(def.animations.len());
        for anim in &def.animations {
            if ids.insert(&anim.id, IdKind::Animation).is_some() {
                return Err(format!("duplicate id '{}'", anim.id));
            }
            let animation = self
                .animation(anim, &nodes)
                .map_err(|e| format!("animation '{}': {e}", anim.id))?;
            animations.push(animation);
        }

        Ok(Artboard {
            id: def.id.clone(),
            name: def.name.clone(),
            width,
            height,
            background,
            nodes,
            paints: self.paints,
            stops: self.stops,
            curves: self.curves,
            animations,
        })
    }

    fn nodes<'a>(
        &mut self,
        defs: &'a [f::Node],
        ids: &mut HashMap<&'a str, IdKind>,
    ) -> Result<Nodes> {
        let mut nodes = Nodes::default();
        // Ancestors of the current position in the pre-order walk.
        let mut open: Vec<usize> = Vec::new();
        nodes.subtree_end = vec![defs.len() as u32; defs.len()];
        // Clips in effect at each node, and clips among each node's children
        // so far (index `defs.len()` stands for the artboard root).
        let mut clips_at = vec![0u32; defs.len()];
        let mut child_clips = vec![0u32; defs.len() + 1];

        for (i, def) in defs.iter().enumerate() {
            let at = |e: String| format!("node '{}': {e}", def.id);
            if ids.insert(&def.id, IdKind::Node(i)).is_some() {
                return Err(format!("duplicate id '{}'", def.id));
            }

            let parent = match def.parent.as_deref() {
                None => None,
                Some(parent) => match ids.get(parent) {
                    Some(&IdKind::Node(p)) if p != i => Some(p),
                    Some(IdKind::Animation) => {
                        return Err(at(format!("parent '{parent}' is not a node")));
                    }
                    _ if defs.iter().any(|n| n.id == parent) => {
                        return Err(at(format!(
                            "parent '{parent}' must be listed before its children"
                        )));
                    }
                    _ => return Err(at(format!("unknown parent '{parent}'"))),
                },
            };

            // Close every open subtree that does not contain this node.
            while let Some(&top) = open.last() {
                if Some(top) == parent {
                    break;
                }
                nodes.subtree_end[top] = i as u32;
                open.pop();
            }
            if let Some(p) = parent {
                if open.last() != Some(&p) {
                    return Err(at(format!(
                        "nodes must be in pre-order: the subtree of parent '{}' already ended",
                        defs[p].id
                    )));
                }
                if nodes.shape[p] != Shape::Group {
                    return Err(at(format!("parent '{}' is not a group", defs[p].id)));
                }
            }
            open.push(i);

            let slot = parent.unwrap_or(defs.len());
            clips_at[i] = parent.map_or(0, |p| clips_at[p]) + child_clips[slot];
            if def.clip {
                if def.kind == f::NodeType::Group {
                    return Err(at("only shapes can clip, not groups".into()));
                }
                if clips_at[i] >= MAX_CLIP_DEPTH {
                    return Err(at(format!("clips nest more than {MAX_CLIP_DEPTH} deep")));
                }
                child_clips[slot] += 1;
            }

            nodes.ids.push(def.id.clone());
            nodes.parent.push(parent.map(|p| NodeId(p as u32)));
            nodes.shape.push(shape(def).map_err(at)?);
            nodes.clip.push(def.clip);
            nodes.paints.push(self.node_paints(def).map_err(at)?);
            let t = &def.transform;
            let opacity = def.opacity.unwrap_or(1.0);
            if !(0.0..=1.0).contains(&opacity) {
                return Err(at("opacity must be between 0 and 1".into()));
            }
            let props = [
                t.x, t.y, t.rotation, t.scale_x, t.scale_y, t.origin_x, t.origin_y, opacity,
            ];
            for (column, value) in nodes.props.iter_mut().zip(props) {
                column.push(finite(value, "transform").map_err(at)?);
            }
        }
        Ok(nodes)
    }

    fn node_paints(&mut self, def: &f::Node) -> Result<PaintRange> {
        if def.kind == f::NodeType::Group && !(def.fills.is_empty() && def.strokes.is_empty()) {
            return Err("groups cannot have fills or strokes".into());
        }
        let start = self.paints.len() as u32;
        for (i, fill) in def.fills.iter().enumerate() {
            let paint = self
                .paint(fill, false)
                .map_err(|e| format!("fills.{i}: {e}"))?;
            self.paints.push(paint);
        }
        for (i, stroke) in def.strokes.iter().enumerate() {
            let paint = self
                .paint(stroke, true)
                .map_err(|e| format!("strokes.{i}: {e}"))?;
            self.paints.push(paint);
        }
        Ok(PaintRange {
            start,
            fills: def.fills.len() as u32,
            strokes: def.strokes.len() as u32,
        })
    }

    fn paint(&mut self, def: &f::Paint, is_stroke: bool) -> Result<Paint> {
        let kind = match def.kind {
            f::PaintType::Solid => {
                let c = def.color.as_deref().ok_or("solid paint needs 'color'")?;
                PaintKind::Solid(color(c, "color")?)
            }
            f::PaintType::Linear => PaintKind::Linear {
                start: point(def.start, "start")?,
                end: point(def.end, "end")?,
                stops: self.gradient_stops(&def.stops)?,
            },
            f::PaintType::Radial => PaintKind::Radial {
                center: point(def.center, "center")?,
                radius: non_negative(def.radius.ok_or("radial paint needs 'radius'")?, "radius")?,
                stops: self.gradient_stops(&def.stops)?,
            },
        };
        let stroke = if is_stroke {
            Some(StrokeStyle {
                width: non_negative(def.width.unwrap_or(1.0), "width")?,
                cap: def.cap.unwrap_or_default(),
                join: def.join.unwrap_or_default(),
                miter_limit: non_negative(def.miter_limit.unwrap_or(4.0), "miterLimit")?,
            })
        } else {
            if def.width.is_some()
                || def.cap.is_some()
                || def.join.is_some()
                || def.miter_limit.is_some()
            {
                return Err("width, cap, join and miterLimit only apply to strokes".into());
            }
            None
        };
        Ok(Paint { kind, stroke })
    }

    fn gradient_stops(&mut self, defs: &[f::GradientStop]) -> Result<StopRange> {
        if defs.is_empty() {
            return Err("gradient needs at least one stop".into());
        }
        let start = self.stops.len() as u32;
        let mut previous = 0.0;
        for def in defs {
            if !(0.0..=1.0).contains(&def.offset) || def.offset < previous {
                return Err("stop offsets must be between 0 and 1, in increasing order".into());
            }
            previous = def.offset;
            self.stops.push(GradientStop {
                offset: def.offset,
                color: color(&def.color, "stop color")?,
            });
        }
        Ok(StopRange {
            start,
            len: defs.len() as u32,
        })
    }

    fn animation(&mut self, def: &f::Animation, nodes: &Nodes) -> Result<Animation> {
        let duration = non_negative(def.duration, "duration")?;
        let mut tracks: Vec<Track> = Vec::with_capacity(def.tracks.len());
        for track in &def.tracks {
            let at = |e: String| format!("track '{}.{}': {e}", track.node, track.prop);
            let track = self.track(track, nodes).map_err(at)?;
            if tracks.iter().any(|t| t.target == track.target) {
                return Err(at("animated twice".into()));
            }
            tracks.push(track);
        }
        Ok(Animation {
            id: def.id.clone(),
            name: def.name.clone(),
            duration,
            loop_mode: def.loop_mode,
            tracks,
        })
    }

    fn track(&mut self, def: &f::Track, nodes: &Nodes) -> Result<Track> {
        let node = nodes
            .ids
            .iter()
            .position(|id| *id == def.node)
            .ok_or_else(|| format!("unknown node '{}'", def.node))?;
        let (target, is_color) = self.target(&def.prop, node, nodes)?;
        if def.keys.is_empty() {
            return Err("needs at least one key".into());
        }

        let mut times = Vec::with_capacity(def.keys.len());
        let mut numbers = Vec::new();
        let mut colors = Vec::new();
        let mut eases = Vec::with_capacity(def.keys.len());
        for (i, key) in def.keys.iter().enumerate() {
            let at = |e: String| format!("key {i}: {e}");
            let t = finite(key.t, "t").map_err(at)?;
            if times.last().is_some_and(|&previous| t < previous) {
                return Err(at("key times must not decrease".into()));
            }
            times.push(t);
            match (&key.v, is_color) {
                (f::KeyValue::Number(n), false) => numbers.push(finite(*n, "v").map_err(at)?),
                (f::KeyValue::Color(c), true) => colors.push(color(c, "v").map_err(at)?),
                (_, true) => return Err(at("value must be a color".into())),
                (_, false) => return Err(at("value must be a number".into())),
            }
            eases.push(self.ease(key.ease).map_err(at)?);
        }
        Ok(Track {
            target,
            times,
            values: if is_color {
                TrackValues::Color(colors)
            } else {
                TrackValues::Number(numbers)
            },
            eases,
        })
    }

    /// Resolves a property path on node `node`. Returns the target and whether
    /// it takes color values.
    fn target(&self, prop: &str, node: usize, nodes: &Nodes) -> Result<(Target, bool)> {
        let node_prop = |p| Ok((Target::Node(NodeId(node as u32), p), false));
        let parts: Vec<&str> = prop.split('.').collect();
        match parts.as_slice() {
            ["x"] => node_prop(NodeProp::X),
            ["y"] => node_prop(NodeProp::Y),
            ["rotation"] => node_prop(NodeProp::Rotation),
            ["scaleX"] => node_prop(NodeProp::ScaleX),
            ["scaleY"] => node_prop(NodeProp::ScaleY),
            ["originX"] => node_prop(NodeProp::OriginX),
            ["originY"] => node_prop(NodeProp::OriginY),
            ["opacity"] => node_prop(NodeProp::Opacity),
            [list @ ("fills" | "strokes"), index, rest @ ..] => {
                let range = nodes.paints[node];
                let (paints, is_stroke) = if *list == "fills" {
                    (range.fills(), false)
                } else {
                    (range.strokes(), true)
                };
                let paint = index
                    .parse::<usize>()
                    .ok()
                    .filter(|&i| i < paints.len())
                    .map(|i| paints.start + i)
                    .ok_or_else(|| format!("node has no {list}.{index}"))?;
                let stops = match self.paints[paint].kind {
                    PaintKind::Solid(_) => None,
                    PaintKind::Linear { stops, .. } | PaintKind::Radial { stops, .. } => {
                        Some(stops)
                    }
                };
                match (rest, stops) {
                    (["color"], None) => Ok((Target::PaintColor(paint as u32), true)),
                    (["width"], _) if is_stroke => Ok((Target::StrokeWidth(paint as u32), false)),
                    (["stops", stop, field @ ("color" | "offset")], Some(stops)) => {
                        let stop = stop
                            .parse::<u32>()
                            .ok()
                            .filter(|&s| s < stops.len)
                            .map(|s| stops.start + s)
                            .ok_or_else(|| format!("gradient has no stop {stop}"))?;
                        Ok(if *field == "color" {
                            (Target::StopColor(stop), true)
                        } else {
                            (Target::StopOffset(stop), false)
                        })
                    }
                    _ => Err(format!("cannot animate '{prop}'")),
                }
            }
            _ => Err(format!("cannot animate '{prop}'")),
        }
    }

    fn ease(&mut self, def: Option<f::Ease>) -> Result<Ease> {
        Ok(match def {
            None | Some(f::Ease::Named(f::EaseName::Linear)) => Ease::Linear,
            Some(f::Ease::Named(f::EaseName::Hold)) => Ease::Hold,
            Some(f::Ease::Cubic(points)) => {
                let [x1, y1, x2, y2] = points;
                if points.iter().any(|v| !v.is_finite())
                    || !(0.0..=1.0).contains(&x1)
                    || !(0.0..=1.0).contains(&x2)
                {
                    return Err("ease x1 and x2 must be between 0 and 1".into());
                }
                let index = match self
                    .curves
                    .iter()
                    .position(|c| c.control_points() == points)
                {
                    Some(index) => index,
                    None => {
                        self.curves.push(CubicBezier::new(x1, y1, x2, y2));
                        self.curves.len() - 1
                    }
                };
                Ease::Cubic(index as u32)
            }
        })
    }
}

enum IdKind {
    Node(usize),
    Animation,
}

fn shape(def: &f::Node) -> Result<Shape> {
    let size = |v: Option<f32>, name: &str| {
        non_negative(v.ok_or_else(|| format!("needs '{name}'"))?, name)
    };
    Ok(match def.kind {
        f::NodeType::Group => Shape::Group,
        f::NodeType::Rect => Shape::Rect {
            w: size(def.w, "w")?,
            h: size(def.h, "h")?,
            r: non_negative(def.r.unwrap_or(0.0), "r")?,
        },
        f::NodeType::Ellipse => Shape::Ellipse {
            w: size(def.w, "w")?,
            h: size(def.h, "h")?,
        },
        f::NodeType::Path => {
            if def.vertices.is_some() || def.closed.is_some() {
                return Err("'vertices' and 'closed' were replaced by \
                     'contours': [{ \"closed\": ..., \"vertices\": [...] }]"
                    .into());
            }
            let defs = def.contours.as_ref().ok_or("needs 'contours'")?;
            let mut contours = Vec::with_capacity(defs.len());
            for contour in defs {
                let mut vertices = Vec::with_capacity(contour.vertices.len());
                for v in &contour.vertices {
                    let handle =
                        |h: Option<[f32; 2]>| h.map(|p| point(Some(p), "handle")).transpose();
                    vertices.push(Vertex {
                        x: finite(v.x, "vertex")?,
                        y: finite(v.y, "vertex")?,
                        in_handle: handle(v.in_handle)?,
                        out_handle: handle(v.out_handle)?,
                    });
                }
                contours.push(Contour {
                    vertices,
                    closed: contour.closed,
                });
            }
            Shape::Path {
                contours,
                fill_rule: def.fill_rule.unwrap_or_default(),
            }
        }
    })
}

fn color(hex: &str, what: &str) -> Result<Color> {
    Color::from_hex(hex).ok_or_else(|| format!("{what} '{hex}' is not #RRGGBB or #RRGGBBAA"))
}

fn finite(v: f32, what: &str) -> Result<f32> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("{what} is out of range"))
    }
}

fn non_negative(v: f32, what: &str) -> Result<f32> {
    if v.is_finite() && v >= 0.0 {
        Ok(v)
    } else {
        Err(format!("{what} must be zero or positive"))
    }
}

fn point(p: Option<[f32; 2]>, what: &str) -> Result<[f32; 2]> {
    let [x, y] = p.ok_or_else(|| format!("needs '{what}'"))?;
    Ok([finite(x, what)?, finite(y, what)?])
}
