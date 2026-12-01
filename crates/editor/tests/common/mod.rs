//! Test helpers shared by the editor's integration tests.

#![allow(dead_code)]

use std::fmt::Write;

use animate_core::NodeId;
use animate_editor::{Editor, Projection};

/// Everything a renderer reads from a projection, as text.
pub fn dump(p: &Projection) -> String {
    let instance = p.instance();
    let template = instance.artboard();
    let mut out = format!("{template:?}\n");
    for i in 0..template.nodes.len() {
        let id = NodeId(i as u32);
        writeln!(
            out,
            "{i}: {:?} {}",
            instance.world_transform(id),
            instance.world_opacity(id)
        )
        .unwrap();
    }
    writeln!(out, "{:?}\n{:?}", instance.paints(), instance.stops()).unwrap();
    out
}

/// Panics unless every projection equals one built from scratch.
pub fn assert_projections_fresh(editor: &Editor) {
    let doc = editor.doc();
    for (key, _) in doc.artboards() {
        let p = editor.projection(key).expect("every artboard is projected");
        let fresh = Projection::build(doc, key, p.animation(), p.time()).expect("loads");
        assert_eq!(dump(p), dump(&fresh), "projection of {key:?} is stale");
    }
}

pub const TWO_SHAPES: &str = r##"{ "version": 1, "artboards": [{
    "id": "ab", "name": "Main", "width": 200, "height": 100, "background": "#FFFFFF",
    "nodes": [
      { "id": "g", "type": "group", "transform": { "x": 50 } },
      { "id": "r", "type": "rect", "parent": "g", "w": 40, "h": 20,
        "fills": [{ "type": "solid", "color": "#FF0000" }],
        "strokes": [{ "type": "linear", "start": [0, 0], "end": [10, 0], "width": 2,
          "stops": [{ "offset": 0, "color": "#000000" }, { "offset": 1, "color": "#0000FF" }] }] },
      { "id": "e", "type": "ellipse", "transform": { "x": 150, "y": 50 }, "w": 30, "h": 30,
        "fills": [{ "type": "solid", "color": "#00FF00" }] }
    ],
    "animations": [{ "id": "a", "name": "move", "duration": 1, "loop": "loop",
      "tracks": [
        { "node": "r", "prop": "x", "keys": [{ "t": 0, "v": 0 }, { "t": 1, "v": 20 }] },
        { "node": "r", "prop": "fills.0.color", "keys": [{ "t": 0, "v": "#FF0000" }, { "t": 1, "v": "#0000FF" }] }
      ] }]
  }] }"##;
