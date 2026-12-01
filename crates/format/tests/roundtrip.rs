//! Serialization (`editor` feature): every fixture survives a write and a
//! read unchanged, and the editor's extension objects round-trip.

#![cfg(feature = "editor")]

use std::fs;

use animate_format::{File, editor::HandleMode, parse_json, to_json};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

#[test]
fn fixtures_round_trip() {
    let mut count = 0;
    for entry in fs::read_dir(FIXTURES).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let file = parse_json(&fs::read_to_string(&path).unwrap()).unwrap();
        for pretty in [false, true] {
            let json = to_json(&file, pretty);
            let again =
                parse_json(&json).unwrap_or_else(|e| panic!("{}: {e}\n{json}", path.display()));
            assert_eq!(again, file, "{}", path.display());
        }
        count += 1;
    }
    assert!(count > 0);
}

#[test]
fn defaults_are_left_out() {
    let file = parse_json(
        r##"{ "version": 1, "artboards": [{ "id": "a", "name": "A", "width": 1, "height": 1,
            "nodes": [{ "id": "n", "type": "rect", "w": 1, "h": 1,
                        "transform": { "x": 0, "scaleX": 1 }, "clip": false }] }] }"##,
    )
    .unwrap();
    assert_eq!(
        to_json(&file, false),
        r#"{"version":1,"artboards":[{"id":"a","name":"A","width":1.0,"height":1.0,"nodes":[{"id":"n","type":"rect","w":1.0,"h":1.0}]}]}"#
    );
}

#[test]
fn editor_objects_round_trip() {
    let json = r##"{ "version": 1,
        "editor": { "view": { "x": -10, "y": 5, "zoom": 2 }, "activeArtboard": "a", "future": 1 },
        "artboards": [{ "id": "a", "name": "A", "width": 100, "height": 50,
            "editor": { "x": 300, "y": 0, "guides": [{ "axis": "x", "position": 50 }] },
            "nodes": [{ "id": "p", "type": "path", "editor": { "hidden": true, "locked": true },
                "contours": [{ "closed": true, "vertices": [
                    { "x": 0, "y": 0, "out": [5, 0], "editor": { "mode": "mirrored" } },
                    { "x": 10, "y": 0 } ] }] }] }] }"##;
    let file: File = parse_json(json).unwrap();
    let editor = file.editor.as_ref().unwrap();
    assert_eq!(editor.view.unwrap().zoom, 2.0);
    assert_eq!(editor.active_artboard.as_deref(), Some("a"));
    let artboard = &file.artboards[0];
    assert_eq!(artboard.editor.as_ref().unwrap().guides.len(), 1);
    let node = &artboard.nodes[0];
    assert!(node.editor.unwrap().hidden);
    let vertex = node.contours.as_ref().unwrap()[0].vertices[0];
    assert_eq!(vertex.editor.unwrap().mode, HandleMode::Mirrored);

    assert_eq!(parse_json(&to_json(&file, false)).unwrap(), file);
}
