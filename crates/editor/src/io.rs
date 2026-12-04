//! Conversion between files (`animate_format` types) and the [`Document`]:
//! opening, saving (project files, with editor data) and exporting (runtime
//! files, without editor data or hidden nodes).

use std::collections::HashMap;

use animate_core::{LoadError, StrokeStyle};
use animate_format::{
    self as f, FORMAT_VERSION,
    editor::{ArtboardEditor, FileEditor, NodeEditor, VertexEditor},
};

use crate::model::*;

/// Space between artboards laid out automatically, in canvas units.
pub const ARTBOARD_GAP: f32 = 80.0;

/// Where a new artboard goes: right of the others with the gap, level with
/// the first.
pub fn next_artboard_position(doc: &Document) -> [f32; 2] {
    let x = doc
        .artboards()
        .map(|(_, a)| a.data.position[0] + a.data.width + ARTBOARD_GAP)
        .fold(0.0, f32::max);
    let y = doc
        .artboards()
        .next()
        .map_or(0.0, |(_, a)| a.data.position[1]);
    [x, y]
}

/// What a file is written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A project file: everything, including editor data and hidden nodes.
    Save,
    /// A runtime file: no editor data; hidden nodes and their tracks are
    /// left out.
    Export,
}

/// Parses, validates (with the runtime's loader) and opens a file. Project
/// files and plain runtime files both work.
pub fn open(json: &str) -> Result<Document, LoadError> {
    let file = f::parse_json(json)?;
    animate_core::load(&file)?;
    Ok(from_file(&file))
}

/// Writes the document as JSON. Project files are indented; runtime files
/// are minified.
pub fn write(doc: &Document, mode: Mode) -> String {
    f::to_json(&to_file(doc, mode), mode == Mode::Save)
}

/// Builds a document from a file that `animate_core::load` accepted.
///
/// # Panics
/// On files the loader rejects (unknown parents, bad colors, ...).
pub fn from_file(file: &f::File) -> Document {
    let mut doc = Document::default();
    for def in &file.artboards {
        let editor = def.editor.clone().unwrap_or_default();
        let artboard = doc.artboards.insert(Artboard {
            data: ArtboardData {
                id: def.id.clone(),
                name: def.name.clone(),
                width: def.width,
                height: def.height,
                background: def.background.as_deref().map(color),
                position: [editor.x, editor.y],
                guides: editor.guides,
            },
            children: Vec::new(),
            animations: Vec::new(),
            attached: true,
        });
        doc.artboard_order.push(artboard);

        let mut ids: HashMap<&str, NodeKey> = HashMap::new();
        for node in &def.nodes {
            let parent = node.parent.as_deref().map(|p| ids[p]);
            let key = doc.nodes.insert(Node {
                data: node_data(node),
                artboard,
                parent,
                children: Vec::new(),
                attached: true,
            });
            if node.editor.is_some_and(|e| e.expanded) {
                doc.meta.expanded.insert(key);
            }
            ids.insert(&node.id, key);
            match parent {
                Some(p) => doc.nodes[p].children.push(key),
                None => doc.artboards[artboard].children.push(key),
            }
        }

        for anim in &def.animations {
            let mut tracks = Vec::with_capacity(anim.tracks.len());
            for track in &anim.tracks {
                let keys = track
                    .keys
                    .iter()
                    .map(|k| Key {
                        id: doc.new_key_id(),
                        t: k.t,
                        v: match &k.v {
                            f::KeyValue::Number(n) => KeyValue::Number(*n),
                            f::KeyValue::Color(c) => KeyValue::Color(color(c)),
                        },
                        ease: match k.ease {
                            None | Some(f::Ease::Named(f::EaseName::Linear)) => Ease::Linear,
                            Some(f::Ease::Named(f::EaseName::Hold)) => Ease::Hold,
                            Some(f::Ease::Cubic(p)) => Ease::Cubic(p),
                        },
                    })
                    .collect();
                tracks.push(Track {
                    node: ids[track.node.as_str()],
                    prop: PropPath::parse(&track.prop).expect("validated property"),
                    keys,
                });
            }
            let key = doc.animations.insert(Animation {
                data: AnimationData {
                    id: anim.id.clone(),
                    name: anim.name.clone(),
                    duration: anim.duration,
                    fps: anim.fps,
                    loop_mode: anim.loop_mode,
                },
                artboard,
                tracks,
                attached: true,
            });
            doc.artboards[artboard].animations.push(key);
        }
    }

    // Runtime files have no canvas positions: lay the artboards out in a row.
    if file.artboards.iter().all(|a| a.editor.is_none()) {
        let mut x = 0.0;
        for &key in &doc.artboard_order {
            let data = &mut doc.artboards[key].data;
            data.position = [x, 0.0];
            x += data.width + ARTBOARD_GAP;
        }
    }

    if let Some(editor) = &file.editor {
        doc.meta.view = editor.view;
        let active = editor.active_artboard.as_deref().and_then(|id| {
            doc.artboards()
                .find(|(_, a)| a.data.id == id)
                .map(|(k, _)| k)
        });
        doc.meta.active_artboard = active;
        doc.meta.active_animation = active.and_then(|ab| {
            let id = editor.active_animation.as_deref()?;
            doc.artboards[ab]
                .animations
                .iter()
                .copied()
                .find(|&a| doc.animations[a].data.id == id)
        });
    }
    doc
}

fn node_data(def: &f::Node) -> NodeData {
    let geometry = match def.kind {
        f::NodeType::Group => Geometry::Group,
        f::NodeType::Rect => Geometry::Rect {
            w: def.w.unwrap_or(0.0),
            h: def.h.unwrap_or(0.0),
            r: def.r.unwrap_or(0.0),
        },
        f::NodeType::Ellipse => Geometry::Ellipse {
            w: def.w.unwrap_or(0.0),
            h: def.h.unwrap_or(0.0),
        },
        f::NodeType::Path => Geometry::Path {
            contours: def
                .contours
                .iter()
                .flatten()
                .map(|c| Contour {
                    closed: c.closed,
                    vertices: c
                        .vertices
                        .iter()
                        .map(|v| Vertex {
                            x: v.x,
                            y: v.y,
                            in_handle: v.in_handle,
                            out_handle: v.out_handle,
                            mode: v.editor.map_or(HandleMode::Corner, |e| e.mode),
                        })
                        .collect(),
                })
                .collect(),
            fill_rule: def.fill_rule.unwrap_or_default(),
        },
    };
    let editor = def.editor.unwrap_or_default();
    NodeData {
        id: def.id.clone(),
        name: def.name.clone(),
        geometry,
        transform: def.transform,
        opacity: def.opacity.unwrap_or(1.0),
        clip: def.clip,
        fills: def.fills.iter().map(|p| paint(p, false)).collect(),
        strokes: def.strokes.iter().map(|p| paint(p, true)).collect(),
        hidden: editor.hidden,
        locked: editor.locked,
    }
}

/// The loader's defaults apply (stroke width 1, miter limit 4).
fn paint(def: &f::Paint, is_stroke: bool) -> Paint {
    let stops = || {
        def.stops
            .iter()
            .map(|s| Stop {
                offset: s.offset,
                color: color(&s.color),
            })
            .collect()
    };
    Paint {
        kind: match def.kind {
            f::PaintType::Solid => {
                PaintKind::Solid(def.color.as_deref().map_or(Rgba8::BLACK, color))
            }
            f::PaintType::Linear => PaintKind::Linear {
                start: def.start.unwrap_or_default(),
                end: def.end.unwrap_or_default(),
                stops: stops(),
            },
            f::PaintType::Radial => PaintKind::Radial {
                center: def.center.unwrap_or_default(),
                radius: def.radius.unwrap_or(0.0),
                stops: stops(),
            },
        },
        stroke: is_stroke.then(|| StrokeStyle {
            width: def.width.unwrap_or(1.0),
            cap: def.cap.unwrap_or_default(),
            join: def.join.unwrap_or_default(),
            miter_limit: def.miter_limit.unwrap_or(4.0),
        }),
    }
}

fn color(hex: &str) -> Rgba8 {
    Rgba8::from_hex(hex).expect("validated color")
}

/// A paint from its file form, for edits from outside (the loader has not
/// checked it). Value rules are checked by the commands.
pub(crate) fn paint_from_format(def: &f::Paint, is_stroke: bool) -> Result<Paint, String> {
    let colors = def.color.iter().chain(def.stops.iter().map(|s| &s.color));
    for c in colors {
        if Rgba8::from_hex(c).is_none() {
            return Err(format!("invalid color {c:?}"));
        }
    }
    Ok(paint(def, is_stroke))
}

/// Builds the file for every attached artboard.
pub fn to_file(doc: &Document, mode: Mode) -> f::File {
    let artboards = doc
        .artboards()
        .map(|(key, _)| artboard_to_format(doc, key, mode).0)
        .collect();
    let editor = (mode == Mode::Save).then(|| {
        let active_artboard = doc
            .meta
            .active_artboard
            .filter(|&k| doc.artboards.get(k).is_some_and(|a| a.attached));
        FileEditor {
            view: doc.meta.view,
            active_artboard: active_artboard.map(|k| doc.artboards[k].data.id.clone()),
            active_animation: doc
                .meta
                .active_animation
                .filter(|&a| doc.is_live_animation(a))
                .filter(|&a| Some(doc.animations[a].artboard) == active_artboard)
                .map(|a| doc.animations[a].data.id.clone()),
        }
    });
    f::File {
        version: FORMAT_VERSION,
        artboards,
        editor: editor.filter(|e| *e != FileEditor::default()),
    }
}

/// One artboard in file form, and the keys of the nodes written, in file
/// order.
pub fn artboard_to_format(
    doc: &Document,
    key: ArtboardKey,
    mode: Mode,
) -> (f::Artboard, Vec<NodeKey>) {
    let artboard = &doc.artboards[key];
    let export = mode == Mode::Export;

    // Pre-order, leaving out hidden subtrees on export.
    let mut order = Vec::new();
    let mut stack: Vec<NodeKey> = artboard.children.iter().rev().copied().collect();
    while let Some(k) = stack.pop() {
        let node = &doc.nodes[k];
        if export && node.data.hidden {
            continue;
        }
        order.push(k);
        stack.extend(node.children.iter().rev());
    }

    let nodes = order
        .iter()
        .map(|&k| {
            let node = &doc.nodes[k];
            node_to_format(
                &node.data,
                node.parent.map(|p| doc.nodes[p].data.id.clone()),
                doc.meta.expanded.contains(&k),
                mode,
            )
        })
        .collect();

    let written: HashMap<NodeKey, ()> = order.iter().map(|&k| (k, ())).collect();
    let animations = artboard
        .animations
        .iter()
        .map(|&a| {
            let anim = &doc.animations[a];
            f::Animation {
                id: anim.data.id.clone(),
                name: anim.data.name.clone(),
                duration: anim.data.duration,
                fps: anim.data.fps,
                loop_mode: anim.data.loop_mode,
                tracks: anim
                    .tracks
                    .iter()
                    .filter(|t| written.contains_key(&t.node))
                    .map(|t| f::Track {
                        node: doc.nodes[t.node].data.id.clone(),
                        prop: t.prop.to_string(),
                        keys: t.keys.iter().map(key_to_format).collect(),
                    })
                    .collect(),
            }
        })
        .collect();

    let editor = ArtboardEditor {
        x: artboard.data.position[0],
        y: artboard.data.position[1],
        guides: artboard.data.guides.clone(),
    };
    let file_artboard = f::Artboard {
        id: artboard.data.id.clone(),
        name: artboard.data.name.clone(),
        width: artboard.data.width,
        height: artboard.data.height,
        background: artboard.data.background.map(Rgba8::to_hex),
        nodes,
        animations,
        editor: (!export && editor != ArtboardEditor::default()).then_some(editor),
    };
    (file_artboard, order)
}

fn node_to_format(data: &NodeData, parent: Option<String>, expanded: bool, mode: Mode) -> f::Node {
    let save = mode == Mode::Save;
    let (kind, w, h, r, contours, fill_rule) = match &data.geometry {
        Geometry::Group => (f::NodeType::Group, None, None, None, None, None),
        &Geometry::Rect { w, h, r } => (
            f::NodeType::Rect,
            Some(w),
            Some(h),
            (r != 0.0).then_some(r),
            None,
            None,
        ),
        &Geometry::Ellipse { w, h } => (f::NodeType::Ellipse, Some(w), Some(h), None, None, None),
        Geometry::Path {
            contours,
            fill_rule,
        } => (
            f::NodeType::Path,
            None,
            None,
            None,
            Some(
                contours
                    .iter()
                    .map(|c| f::Contour {
                        closed: c.closed,
                        vertices: c
                            .vertices
                            .iter()
                            .map(|v| f::Vertex {
                                x: v.x,
                                y: v.y,
                                in_handle: v.in_handle,
                                out_handle: v.out_handle,
                                editor: (save && v.mode != HandleMode::Corner)
                                    .then_some(VertexEditor { mode: v.mode }),
                            })
                            .collect(),
                    })
                    .collect(),
            ),
            (*fill_rule != FillRule::Nonzero).then_some(*fill_rule),
        ),
    };
    let editor = NodeEditor {
        hidden: data.hidden,
        locked: data.locked,
        expanded,
    };
    f::Node {
        id: data.id.clone(),
        kind,
        parent,
        name: data.name.clone(),
        opacity: (data.opacity != 1.0).then_some(data.opacity),
        transform: data.transform,
        clip: data.clip,
        w,
        h,
        r,
        contours,
        fill_rule,
        vertices: None,
        closed: None,
        fills: data.fills.iter().map(paint_to_format).collect(),
        strokes: data.strokes.iter().map(paint_to_format).collect(),
        editor: (save && editor != NodeEditor::default()).then_some(editor),
    }
}

pub(crate) fn paint_to_format(paint: &Paint) -> f::Paint {
    let stops = |stops: &[Stop]| {
        stops
            .iter()
            .map(|s| f::GradientStop {
                offset: s.offset,
                color: s.color.to_hex(),
            })
            .collect()
    };
    let mut out = f::Paint {
        kind: f::PaintType::Solid,
        color: None,
        start: None,
        end: None,
        center: None,
        radius: None,
        stops: Vec::new(),
        width: None,
        cap: None,
        join: None,
        miter_limit: None,
    };
    match &paint.kind {
        PaintKind::Solid(c) => out.color = Some(c.to_hex()),
        PaintKind::Linear {
            start,
            end,
            stops: s,
        } => {
            out.kind = f::PaintType::Linear;
            out.start = Some(*start);
            out.end = Some(*end);
            out.stops = stops(s);
        }
        PaintKind::Radial {
            center,
            radius,
            stops: s,
        } => {
            out.kind = f::PaintType::Radial;
            out.center = Some(*center);
            out.radius = Some(*radius);
            out.stops = stops(s);
        }
    }
    if let Some(stroke) = paint.stroke {
        out.width = (stroke.width != 1.0).then_some(stroke.width);
        out.cap = (stroke.cap != Default::default()).then_some(stroke.cap);
        out.join = (stroke.join != Default::default()).then_some(stroke.join);
        out.miter_limit = (stroke.miter_limit != 4.0).then_some(stroke.miter_limit);
    }
    out
}

fn key_to_format(key: &Key) -> f::Key {
    f::Key {
        t: key.t,
        v: match key.v {
            KeyValue::Number(n) => f::KeyValue::Number(n),
            KeyValue::Color(c) => f::KeyValue::Color(c.to_hex()),
        },
        ease: match key.ease {
            Ease::Linear => None,
            Ease::Hold => Some(f::Ease::Named(f::EaseName::Hold)),
            Ease::Cubic(p) => Some(f::Ease::Cubic(p)),
        },
    }
}

/// Builds a one-artboard file for the runtime loader (as exported).
pub(crate) fn single_artboard_file(doc: &Document, key: ArtboardKey) -> (f::File, Vec<NodeKey>) {
    let (artboard, order) = artboard_to_format(doc, key, Mode::Export);
    (
        f::File {
            version: FORMAT_VERSION,
            artboards: vec![artboard],
            editor: None,
        },
        order,
    )
}
