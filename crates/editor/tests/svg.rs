//! SVG import (`docs/design/phase-2-editor.md`, "Milestone 8 plan"): the
//! goldens of every `fixtures/svg` file (report and node tree), imports into
//! an artboard and as a new artboard through the normal projection path,
//! one undo step each, and the workspace's targets and rules.

mod common;

use std::fs;

use animate_core::load_json;
use animate_editor::{svg, *};
use common::{TWO_SHAPES, assert_projections_fresh};

const SVG_FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/svg");

/// Fixtures with report items; the others import exactly (the browser test
/// compares `clips`, `paints-exact`, `shapes` and `transforms` with Chrome).
const REPORTED: [&str; 3] = ["masks.svg", "paints.svg", "unsupported.svg"];

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = fs::read_dir(SVG_FIXTURES)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "svg"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&p).unwrap(),
            )
        })
        .collect();
    out.sort();
    assert!(out.len() >= 8);
    out
}

#[test]
fn goldens() {
    let mut failures = Vec::new();
    for (name, bytes) in fixtures() {
        let import = svg::parse(&bytes, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let text = svg::dump(&import);
        let path = format!("{SVG_FIXTURES}/{}.import.golden", svg::base_name(&name));
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            fs::write(&path, &text).unwrap();
        }
        let golden = fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if golden != text {
            failures.push(path);
        }
    }
    assert!(failures.is_empty(), "UPDATE_GOLDEN=1 rewrites {failures:?}");
}

#[test]
fn exact_fixtures_report_nothing() {
    for (name, bytes) in fixtures() {
        let info = svg::parse(&bytes, &name).unwrap().info;
        assert_eq!(
            !info.items.is_empty(),
            REPORTED.contains(&name.as_str()),
            "{name}: {:?}",
            info.items
        );
    }
}

fn workspace(json: &str) -> Workspace {
    let mut ws = Workspace::new(Editor::open(json).unwrap());
    ws.set_viewport(800.0, 600.0);
    ws.camera = Camera::default();
    // The active artboard is saved but not undoable; start with one set.
    let first = ws.editor.doc().artboards().next().map(|(k, _)| k);
    ws.editor.meta_mut().active_artboard = first;
    ws.take_changes();
    ws
}

fn first_artboard(ws: &Workspace) -> ArtboardKey {
    ws.editor.doc().artboards().next().unwrap().0
}

fn read(name: &str) -> Vec<u8> {
    fs::read(format!("{SVG_FIXTURES}/{name}")).unwrap()
}

fn data(ws: &Workspace, node: NodeKey) -> NodeData {
    ws.editor.doc().node(node).unwrap().data.clone()
}

/// Into the active artboard (centered), into a new artboard (right of the
/// others), and at a drop point (into the artboard under it, or a new one).
#[test]
fn targets_and_placement() {
    let shapes = read("shapes.svg"); // 200 x 150, viewBox scale 0.5
    let mut ws = workspace(TWO_SHAPES); // artboard 200 x 100 at (0, 0)
    let ab = first_artboard(&ws);

    let r = ws
        .import_svg(&shapes, "shapes.svg", svg::SvgTarget::Artboard(None), false)
        .unwrap();
    assert_eq!((r.artboard, r.new_artboard), (ab, false));
    let doc = ws.editor.doc();
    assert_eq!(
        doc.artboard(ab).unwrap().children.last(),
        Some(&r.node),
        "on top"
    );
    let d = data(&ws, r.node);
    assert_eq!(d.name.as_deref(), Some("shapes"));
    let t = d.transform;
    assert_eq!(
        [t.x, t.y, t.scale_x, t.scale_y],
        [0.0, -25.0, 0.5, 0.5],
        "centered"
    );
    assert_eq!(r.info.layers, 8);

    let r = ws
        .import_svg(&shapes, "shapes.svg", svg::SvgTarget::New, false)
        .unwrap();
    assert!(r.new_artboard);
    let a = &ws.editor.doc().artboard(r.artboard).unwrap().data;
    assert_eq!(
        (a.name.as_str(), a.width, a.height, a.position, a.background),
        ("shapes", 200.0, 150.0, [280.0, 0.0], None)
    );
    let t = data(&ws, r.node).transform;
    assert_eq!([t.x, t.y], [0.0, 0.0]);
    assert_eq!(ws.editor.doc().meta.active_artboard, Some(r.artboard));

    // Drops (camera at zoom 1, so screen = canvas).
    let r = ws
        .import_svg(
            &shapes,
            "shapes.svg",
            svg::SvgTarget::At([50.0, 40.0]),
            false,
        )
        .unwrap();
    assert_eq!(r.artboard, ab);
    let t = data(&ws, r.node).transform;
    assert_eq!([t.x, t.y], [-50.0, -35.0], "centered on the point");
    let r = ws
        .import_svg(
            &shapes,
            "shapes.svg",
            svg::SvgTarget::At([700.0, 400.0]),
            false,
        )
        .unwrap();
    assert!(r.new_artboard);
    assert_eq!(
        ws.editor.doc().artboard(r.artboard).unwrap().data.position,
        [700.0, 400.0]
    );

    // With no artboard, the import makes one.
    let mut ws = workspace(TWO_SHAPES);
    let ab = first_artboard(&ws);
    ws.editor
        .apply("Delete", |tx| tx.delete_artboard(ab))
        .unwrap();
    let r = ws
        .import_svg(&shapes, "shapes.svg", svg::SvgTarget::Artboard(None), true)
        .unwrap();
    assert!(r.new_artboard);
    assert_eq!(ws.editor.undo_label(), Some("Paste SVG"));
}

/// Import works in Animate mode like paste (no keys); a new artboard is
/// Design-only.
#[test]
fn animate_mode_imports_into_artboards_only() {
    let shapes = read("shapes.svg");
    let mut ws = workspace(TWO_SHAPES);
    ws.set_animate(true);
    ws.take_status();
    let before = ws.editor.project_json();
    let err = ws
        .import_svg(&shapes, "shapes.svg", svg::SvgTarget::New, false)
        .unwrap_err();
    assert_eq!(err, "Switch to Design mode to add artboards.");
    assert_eq!(ws.take_status().as_deref(), Some(err.as_str()));
    assert_eq!(ws.editor.project_json(), before);

    let r = ws
        .import_svg(&shapes, "shapes.svg", svg::SvgTarget::Artboard(None), false)
        .unwrap();
    assert!(!r.new_artboard);
    let doc = ws.editor.doc();
    let animation = doc.artboard(r.artboard).unwrap().animations[0];
    let tracks = &doc.animation(animation).unwrap().tracks;
    assert!(
        tracks
            .iter()
            .all(|t| !doc.subtree(r.node).contains(&t.node)),
        "no keys"
    );
    assert_projections_fresh(&ws.editor);
}

#[test]
fn errors_change_nothing() {
    let mut ws = workspace(TWO_SHAPES);
    let before = ws.editor.project_json();
    let err = ws
        .import_svg(b"<svg", "bad.svg", svg::SvgTarget::Artboard(None), false)
        .unwrap_err();
    assert!(err.starts_with("This SVG can't be read"), "{err}");
    assert_eq!(ws.take_status().as_deref(), Some(err.as_str()));
    let text =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><text>a</text></svg>"#;
    let err = ws
        .import_svg(text, "text.svg", svg::SvgTarget::Artboard(None), false)
        .unwrap_err();
    assert_eq!(err, "Nothing in this SVG can be imported.");
    assert_eq!(ws.editor.project_json(), before);
    assert!(!ws.editor.can_undo());
}

/// Element IDs become node IDs and names; a second import keeps the names
/// and gets fresh IDs where they are taken.
#[test]
fn ids_and_names() {
    let bytes = read("transforms.svg");
    let mut ws = workspace(TWO_SHAPES);
    let first = ws
        .import_svg(
            &bytes,
            "transforms.svg",
            svg::SvgTarget::Artboard(None),
            false,
        )
        .unwrap();
    let second = ws
        .import_svg(
            &bytes,
            "transforms.svg",
            svg::SvgTarget::Artboard(None),
            false,
        )
        .unwrap();
    let doc = ws.editor.doc();
    let ids = |root: NodeKey| -> Vec<(String, Option<String>)> {
        doc.subtree(root)
            .iter()
            .map(|&n| {
                let d = &doc.node(n).unwrap().data;
                (d.id.clone(), d.name.clone())
            })
            .collect()
    };
    let (a, b) = (ids(first.node), ids(second.node));
    assert!(a.contains(&("star-a".into(), Some("star-a".into()))));
    let star = b
        .iter()
        .find(|(_, name)| name.as_deref() == Some("star-a"))
        .unwrap();
    assert_ne!(star.0, "star-a", "taken IDs are replaced");
    assert!(star.0.starts_with('n'));
    let mut all: Vec<&String> = a.iter().chain(&b).map(|(id, _)| id).collect();
    let n = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), n, "IDs stay unique in the artboard");
}

#[test]
fn json_boundary() {
    use serde_json::{Value, json};
    let mut ws = workspace(TWO_SHAPES);
    let parse = |s: String| -> Value { serde_json::from_str(&s).unwrap() };

    let info = parse(ws.inspect_svg_json(&read("shapes.svg"), "shapes.svg"));
    assert_eq!(
        info,
        json!({ "name": "shapes.svg", "width": 200.0, "height": 150.0, "layers": 8, "items": [] })
    );
    let info = parse(ws.inspect_svg_json(&read("unsupported.svg"), "unsupported.svg"));
    assert_eq!(
        info["items"][0],
        json!({
            "kind": "text", "effect": "dropped", "count": 2,
            "message": "2 text elements left out: text isn't supported yet.",
            "ids": ["title", "caption"]
        })
    );
    assert!(parse(ws.inspect_svg_json(b"nope", "x.svg"))["error"].is_string());
    assert!(!ws.editor.can_undo(), "inspecting edits nothing");

    let ab = animate_editor::json::key_string(first_artboard(&ws));
    let r = parse(ws.import_svg_json(
        &read("shapes.svg"),
        "shapes.svg",
        r#"{ "target": "point", "at": [50, 40] }"#,
    ));
    assert_eq!(r["artboard"], json!(ab));
    assert_eq!(r["newArtboard"], json!(false));
    assert_eq!(r["info"]["layers"], json!(8));
    let selection = parse(ws.selection_json());
    assert_eq!(selection["nodes"], json!([r["node"]]));

    let r = parse(ws.import_svg_json(&read("shapes.svg"), "shapes.svg", r#"{ "target": "new" }"#));
    assert_eq!(r["newArtboard"], json!(true));
    let r = parse(ws.import_svg_json(
        &read("shapes.svg"),
        "shapes.svg",
        &format!(r#"{{ "target": "artboard", "artboard": "{ab}", "paste": true }}"#),
    ));
    assert_eq!(r["artboard"], json!(ab));
    assert_eq!(ws.editor.undo_label(), Some("Paste SVG"));

    for bad in [
        r#"{ "target": "point" }"#,
        r#"{ "target": "moon" }"#,
        r#"{ "where": 1 }"#,
    ] {
        assert!(
            parse(ws.import_svg_json(&read("shapes.svg"), "s.svg", bad))["error"].is_string(),
            "{bad}"
        );
    }
    let r = parse(ws.import_svg_json(b"<svg", "bad.svg", r#"{ "target": "new" }"#));
    assert!(
        r["error"]
            .as_str()
            .unwrap()
            .starts_with("This SVG can't be read")
    );
}

/// A new artboard off-screen is brought into view; one on-screen is not.
#[test]
fn new_artboards_come_into_view() {
    let shapes = read("shapes.svg");
    let mut ws = workspace(TWO_SHAPES);
    ws.import_svg(&shapes, "shapes.svg", svg::SvgTarget::New, false)
        .unwrap();
    assert_eq!(ws.camera, Camera::default(), "visible: no camera move");

    let mut ws = workspace(TWO_SHAPES);
    ws.set_viewport(400.0, 300.0);
    ws.import_svg(&shapes, "shapes.svg", svg::SvgTarget::New, false)
        .unwrap();
    // The artboard (280..480 x 0..150) is centered at zoom 1.
    assert_eq!(
        ws.camera,
        Camera {
            x: 180.0,
            y: -75.0,
            zoom: 1.0
        }
    );
}

/// Panics with the first differing line.
fn assert_same(a: &str, b: &str, what: &str) {
    if let Some((x, y)) = a.lines().zip(b.lines()).find(|(x, y)| x != y) {
        panic!("{what}: {x:?} vs {y:?}");
    }
    assert_eq!(a.lines().count(), b.lines().count(), "{what}");
}

/// Every fixture imports into an artboard and as a new artboard; each is one
/// undo step that restores the file, redo gives it back, projections equal
/// fresh builds and the export loads.
#[test]
fn every_fixture_imports_and_undoes() {
    for (name, bytes) in fixtures() {
        for target in [svg::SvgTarget::Artboard(None), svg::SvgTarget::New] {
            let mut ws = workspace(TWO_SHAPES);
            let before = ws.editor.project_json();
            let result = ws
                .import_svg(&bytes, &name, target, false)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_projections_fresh(&ws.editor);
            load_json(&ws.editor.export().unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(ws.editor.selection().nodes, [result.node], "{name}");
            assert_eq!(ws.editor.undo_label(), Some("Import SVG"));
            let after = ws.editor.project_json();
            ws.undo();
            ws.take_changes(); // as the host does after every call
            assert_same(&ws.editor.project_json(), &before, &format!("{name}: undo"));
            assert_projections_fresh(&ws.editor);
            ws.redo();
            ws.take_changes();
            assert_same(&ws.editor.project_json(), &after, &format!("{name}: redo"));
            assert_projections_fresh(&ws.editor);
        }
    }
}
