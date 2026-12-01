//! The JSON boundary: commands from panels, queries and change sets.

mod common;

use animate_editor::{json::key_string, *};
use common::{TWO_SHAPES, assert_projections_fresh};
use serde_json::{Value, json};

fn workspace() -> Workspace {
    let mut ws = Workspace::new(Editor::open(TWO_SHAPES).unwrap());
    ws.set_viewport(400.0, 300.0);
    ws.camera = Camera::default();
    ws.take_changes();
    ws
}

fn key(ws: &Workspace, id: &str) -> NodeKey {
    let doc = ws.editor.doc();
    doc.artboards()
        .flat_map(|(k, _)| doc.preorder(k))
        .find(|&k| doc.node(k).unwrap().data.id == id)
        .unwrap()
}

fn k(ws: &Workspace, id: &str) -> String {
    key_string(key(ws, id))
}

fn artboard(ws: &Workspace) -> String {
    key_string(ws.editor.doc().artboards().next().unwrap().0)
}

fn apply(ws: &mut Workspace, commands: Value) -> Result<(), EditError> {
    ws.apply_json(&commands.to_string(), None)
}

fn parse(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

#[test]
fn set_node_patches_values_and_paints() {
    let mut ws = workspace();
    let (r, e) = (k(&ws, "r"), k(&ws, "e"));
    apply(
        &mut ws,
        json!([{ "type": "setNode", "node": r, "patch": {
            "name": "Box", "x": 5, "rotation": 30, "opacity": 0.5, "w": 60, "r": 4,
            "fills": [{ "type": "solid", "color": "#00000080" }],
            "strokes": [{ "type": "solid", "color": "#112233", "width": 3, "cap": "round" }]
        } }, { "type": "setNode", "node": e, "patch": {
            "fills": [{ "type": "radial", "center": [0, 0], "radius": 10,
                "stops": [{ "offset": 0, "color": "#FFFFFF" }, { "offset": 1, "color": "#00000080" }] }]
        } }]),
    )
    .unwrap();
    assert_projections_fresh(&ws.editor);

    let node = parse(&ws.node_json(&r));
    assert_eq!(node["name"], "Box");
    assert_eq!(node["type"], "rect");
    assert_eq!(node["x"], 5.0);
    assert_eq!(node["rotation"], 30.0);
    assert_eq!(node["opacity"], 0.5);
    assert_eq!(node["w"], 60.0);
    assert_eq!(node["h"], 20.0, "unchanged");
    assert_eq!(node["r"], 4.0);
    assert_eq!(node["fills"][0]["color"], "#00000080");
    let ellipse = parse(&ws.node_json(&e));
    assert_eq!(ellipse["fills"][0]["type"], "radial");
    assert_eq!(ellipse["fills"][0]["stops"][1]["color"], "#00000080");
    assert_eq!(ellipse["w"], 30.0);
    assert_eq!(ellipse["r"], Value::Null);
    // Stroke settings are written out, defaults included.
    let stroke = &node["strokes"][0];
    assert_eq!(stroke["color"], "#112233");
    assert_eq!(stroke["width"], 3.0);
    assert_eq!(stroke["cap"], "round");
    assert_eq!(stroke["join"], "miter");
    assert_eq!(stroke["miterLimit"], 4.0);

    // Numbers come out in their shortest f32 form.
    apply(
        &mut ws,
        json!([{ "type": "setNode", "node": r, "patch": { "x": 0.1 } }]),
    )
    .unwrap();
    assert!(
        ws.node_json(&r).contains("\"x\":0.1,"),
        "{}",
        ws.node_json(&r)
    );

    // `null` clears the name.
    apply(
        &mut ws,
        json!([{ "type": "setNode", "node": r, "patch": { "name": null } }]),
    )
    .unwrap();
    assert_eq!(parse(&ws.node_json(&r))["name"], Value::Null);
}

#[test]
fn refused_commands_change_nothing() {
    let mut ws = workspace();
    let (r, e, g) = (k(&ws, "r"), k(&ws, "e"), k(&ws, "g"));
    let before = ws.editor.save();
    ws.take_changes_json();
    for (commands, message) in [
        (
            json!([{ "type": "setNode", "node": r, "patch": { "opacity": 2 } }]),
            "opacity",
        ),
        (
            json!([{ "type": "setNode", "node": e, "patch": { "r": 2 } }]),
            "corner radius",
        ),
        (
            json!([{ "type": "setNode", "node": g, "patch": { "w": 2 } }]),
            "only rects",
        ),
        (
            json!([{ "type": "setNode", "node": r, "patch": { "fills": [{ "type": "solid", "color": "red" }] } }]),
            "invalid color",
        ),
        (
            json!([{ "type": "setNode", "node": r, "patch": { "bogus": 1 } }]),
            "unknown field",
        ),
        (
            json!([{ "type": "setNode", "node": "x1", "patch": {} }]),
            "invalid key",
        ),
        (
            json!([{ "type": "setNode", "node": "12345", "patch": {} }]),
            "no such node",
        ),
        (
            json!([{ "type": "moveNode", "node": g, "parent": r, "index": 0 }]),
            "not a group",
        ),
        // A later failure undoes earlier commands of the same batch.
        (
            json!([
                { "type": "setNode", "node": e, "patch": { "x": 1 } },
                { "type": "setNode", "node": r, "patch": { "w": -1 } }
            ]),
            "zero or positive",
        ),
        // The animation keys the red fill's color: removing it does not load.
        (
            json!([{ "type": "setNode", "node": r, "patch": { "fills": [] } }]),
            "fills.0.color",
        ),
    ] {
        let err = apply(&mut ws, commands.clone()).unwrap_err().to_string();
        assert!(err.contains(message), "{commands}: {err}");
        assert_eq!(ws.editor.save(), before, "{commands}");
        let changes = parse(&ws.take_changes_json());
        assert!(
            changes["status"].as_str().unwrap().contains(message),
            "the status shows the error"
        );
    }
    assert!(!ws.editor.can_undo());
}

#[test]
fn a_batch_is_one_undo_step() {
    let mut ws = workspace();
    let (r, e) = (k(&ws, "r"), k(&ws, "e"));
    // Exports: the active artboard follows the selection, and is not undone.
    let before = ws.editor.export().unwrap();
    apply(
        &mut ws,
        json!([
            { "type": "setNode", "node": r, "patch": { "x": 3 } },
            { "type": "setNode", "node": e, "patch": { "hidden": true } },
            { "type": "select", "nodes": [e] }
        ]),
    )
    .unwrap();
    assert_eq!(parse(&ws.history_json())["undoLabel"], "Edit");
    assert_eq!(parse(&ws.selection_json())["nodes"], json!([e]));
    ws.undo();
    assert_eq!(ws.editor.export().unwrap(), before);
    assert_eq!(parse(&ws.selection_json())["nodes"], json!([]));
    ws.redo();
    assert_eq!(parse(&ws.node_json(&e))["hidden"], true);
    assert_projections_fresh(&ws.editor);

    // A selection alone is not an undo step.
    apply(&mut ws, json!([{ "type": "select", "nodes": [r] }])).unwrap();
    assert_eq!(parse(&ws.history_json())["undoLabel"], "Edit");
    // An explicit label wins.
    ws.apply_json(
        &json!([{ "type": "setNode", "node": r, "patch": { "y": 1 } }]).to_string(),
        Some("Change Y"),
    )
    .unwrap();
    assert_eq!(parse(&ws.history_json())["undoLabel"], "Change Y");
}

#[test]
fn layers_artboards_and_structure_edits() {
    let mut ws = workspace();
    let ab = artboard(&ws);
    let (g, r, e) = (k(&ws, "g"), k(&ws, "r"), k(&ws, "e"));
    let layers = parse(&ws.layers_json(&ab));
    assert_eq!(layers[0]["key"], g);
    assert_eq!(layers[0]["type"], "group");
    assert_eq!(layers[0]["children"][0]["key"], r);
    assert_eq!(layers[1]["key"], e);

    // Move `e` into the group, below `r`.
    apply(
        &mut ws,
        json!([{ "type": "moveNode", "node": e, "parent": g, "index": 0 }]),
    )
    .unwrap();
    let changes = parse(&ws.take_changes_json());
    assert_eq!(changes["structure"], json!([ab]));
    let layers = parse(&ws.layers_json(&ab));
    assert_eq!(layers[0]["children"][0]["key"], e);
    assert_eq!(layers[0]["children"][1]["key"], r);
    assert_eq!(layers.as_array().unwrap().len(), 1);
    assert_projections_fresh(&ws.editor);

    // Delete drops the nodes from the selection and their tracks.
    apply(&mut ws, json!([{ "type": "select", "nodes": [r, e] }])).unwrap();
    apply(&mut ws, json!([{ "type": "deleteNodes", "nodes": [r] }])).unwrap();
    assert_eq!(parse(&ws.selection_json())["nodes"], json!([e]));
    assert_eq!(ws.node_json(&r), "null");
    assert!(!ws.editor.export().unwrap().contains("\"r\""));

    // Artboards.
    apply(
        &mut ws,
        json!([{ "type": "addArtboard", "patch": { "name": "Second", "width": 100 } }]),
    )
    .unwrap();
    let artboards = parse(&ws.artboards_json());
    let second = &artboards[1];
    assert_eq!(second["name"], "Second");
    assert_eq!(second["width"], 100.0);
    assert_eq!(second["height"], 300.0);
    assert_eq!(second["background"], "#FFFFFF");
    assert_eq!(
        second["x"],
        200.0 + 80.0,
        "right of the first, with the gap"
    );
    let second_key = second["key"].as_str().unwrap().to_owned();
    let selection = parse(&ws.selection_json());
    assert_eq!(selection["artboard"], second_key);
    assert_eq!(selection["activeArtboard"], second_key);
    assert_eq!(second["active"], true);

    apply(
        &mut ws,
        json!([{ "type": "setArtboard", "artboard": second_key, "patch": { "background": null, "y": 40 } }]),
    )
    .unwrap();
    let artboards = parse(&ws.artboards_json());
    assert_eq!(artboards[1]["background"], Value::Null);
    assert_eq!(artboards[1]["y"], 40.0);
    assert_projections_fresh(&ws.editor);

    apply(
        &mut ws,
        json!([{ "type": "deleteArtboard", "artboard": second_key }]),
    )
    .unwrap();
    assert_eq!(parse(&ws.artboards_json()).as_array().unwrap().len(), 1);
    assert_eq!(ws.layers_json(&second_key), "null");
    ws.undo();
    assert_eq!(parse(&ws.artboards_json()).as_array().unwrap().len(), 2);
}

#[test]
fn change_sets_name_what_changed() {
    let mut ws = workspace();
    let r = k(&ws, "r");
    apply(
        &mut ws,
        json!([{ "type": "setNode", "node": r, "patch": { "x": 3 } }]),
    )
    .unwrap();
    let changes = parse(&ws.take_changes_json());
    assert_eq!(changes["nodes"], json!([r]));
    assert_eq!(changes["structure"], json!([]));
    assert_eq!(changes["history"], true);
    assert_eq!(changes["document"], true);
    assert_eq!(changes["view"], false);
    assert_eq!(changes["status"], Value::Null);
    assert_eq!(parse(&ws.history_json())["dirty"], true);

    // Nothing new: an empty change set.
    let changes = parse(&ws.take_changes_json());
    assert_eq!(changes["nodes"], json!([]));
    assert_eq!(changes["history"], false);

    ws.zoom_by(2.0);
    let changes = parse(&ws.take_changes_json());
    assert_eq!(changes["view"], true);
    let view = parse(&ws.view_json());
    assert_eq!(view["zoom"], 2.0);
    assert_eq!(view["tool"], "select");
}

#[test]
fn panel_gestures_are_one_step_and_yield_to_other_edits() {
    let mut ws = workspace();
    let (r, e) = (k(&ws, "r"), k(&ws, "e"));
    let before = ws.editor.save();

    // Scrubbing x: many updates, one step.
    ws.begin_gesture("Change X");
    for x in [1, 2, 3] {
        ws.update_gesture_json(
            &json!([{ "type": "setNode", "node": r, "patch": { "x": x } }]).to_string(),
        )
        .unwrap();
    }
    ws.commit_gesture();
    assert_eq!(parse(&ws.node_json(&r))["x"], 3.0);
    assert_eq!(parse(&ws.history_json())["undoLabel"], "Change X");
    ws.undo();
    assert_eq!(ws.editor.save(), before);

    // Cancel restores.
    ws.begin_gesture("Change X");
    ws.update_gesture_json(
        &json!([{ "type": "setNode", "node": r, "patch": { "x": 9 } }]).to_string(),
    )
    .unwrap();
    ws.cancel_gesture();
    assert_eq!(ws.editor.save(), before);

    // Another edit during a panel gesture commits the gesture first, and
    // keyboard commands do not panic.
    ws.begin_gesture("Change X");
    ws.update_gesture_json(
        &json!([{ "type": "setNode", "node": r, "patch": { "x": 7 } }]).to_string(),
    )
    .unwrap();
    apply(
        &mut ws,
        json!([{ "type": "setNode", "node": e, "patch": { "y": 7 } }]),
    )
    .unwrap();
    assert!(ws.editor.can_undo() && !ws.editor.is_gesture_active());
    ws.begin_gesture("Change X");
    apply(&mut ws, json!([{ "type": "select", "nodes": [e] }])).unwrap();
    ws.begin_gesture("Change X");
    ws.nudge([1.0, 0.0]);
    ws.begin_gesture("Change X");
    ws.delete_selection();
    ws.begin_gesture("Change X");
    ws.pointer_down(Pointer::at(1.0, 1.0));
    ws.pointer_up(Pointer::at(1.0, 1.0));
    // Updates without a gesture do nothing.
    ws.update_gesture_json(
        &json!([{ "type": "setNode", "node": r, "patch": { "x": 100 } }]).to_string(),
    )
    .unwrap();
    assert_ne!(parse(&ws.node_json(&r))["x"], 100.0);
    assert_projections_fresh(&ws.editor);
}

#[test]
fn artboard_labels_follow_the_camera() {
    let mut ws = workspace();
    ws.camera = Camera {
        x: -10.0,
        y: -20.0,
        zoom: 2.0,
    };
    let labels = parse(&ws.artboard_labels_json());
    assert_eq!(labels[0]["name"], "Main");
    assert_eq!(labels[0]["x"], 20.0);
    assert_eq!(labels[0]["y"], 40.0);
    assert_eq!(labels[0]["width"], 400.0);
    assert_eq!(labels[0]["height"], 200.0);
}

#[test]
fn expansion_is_saved_but_not_undoable() {
    let mut ws = workspace();
    let (ab, g) = (artboard(&ws), k(&ws, "g"));
    assert_eq!(parse(&ws.layers_json(&ab))[0]["expanded"], false);

    ws.set_expanded_json(&g, true);
    let changes = parse(&ws.take_changes_json());
    assert_eq!(changes["structure"], json!([ab]), "the layer tree changed");
    assert_eq!(changes["document"], false);
    assert_eq!(parse(&ws.layers_json(&ab))[0]["expanded"], true);
    assert!(!ws.editor.can_undo(), "not an undo step");
    assert!(!ws.editor.is_dirty());

    // Saved with the project (not marking it saved), and opened again.
    let project = ws.editor.project_json();
    assert!(project.contains("\"expanded\": true"), "{project}");
    assert!(!ws.editor.export().unwrap().contains("expanded"));
    let reopened = Workspace::new(Editor::open(&project).unwrap());
    assert_eq!(parse(&reopened.layers_json(&ab))[0]["expanded"], true);

    // An edit and its undo leave the expansion alone.
    apply(
        &mut ws,
        json!([{ "type": "setNode", "node": g, "patch": { "name": "G" } }]),
    )
    .unwrap();
    ws.undo();
    assert_eq!(parse(&ws.layers_json(&ab))[0]["expanded"], true);

    ws.set_expanded_json(&g, false);
    ws.set_expanded_json("bogus", true);
    assert_eq!(parse(&ws.layers_json(&ab))[0]["expanded"], false);
}
