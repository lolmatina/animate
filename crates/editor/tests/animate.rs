//! Milestone 6: Design and Animate modes, keyed edits, playback. Driven by
//! scripted pointer events and JSON, checked against the document and undo.

mod common;

use animate_editor::*;
use common::{TWO_SHAPES, assert_projections_fresh};

/// TWO_SHAPES (artboard 200 x 100 at the origin; group `g` at (50, 0) with
/// rect `r` 40 x 20, whose `x` is keyed 0 → 20 over 1 s; ellipse `e` 30 x 30
/// at (150, 50)) at zoom 1, snapping off.
fn workspace(json: &str) -> Workspace {
    let mut ws = Workspace::new(Editor::open(json).unwrap());
    ws.set_viewport(400.0, 300.0);
    ws.camera = Camera::default();
    ws.snapping = SnapSettings {
        pixels: false,
        objects: false,
    };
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

fn data(ws: &Workspace, node: NodeKey) -> NodeData {
    ws.editor.doc().node(node).unwrap().data.clone()
}

fn animation(ws: &Workspace) -> AnimationKey {
    ws.animation().expect("an animation is shown")
}

/// `(t, value)` of a number track.
fn track(ws: &Workspace, node: NodeKey, prop: PropPath) -> Option<Vec<(f32, f32)>> {
    let keys = ws.editor.doc().track_keys(animation(ws), node, prop)?;
    Some(
        keys.iter()
            .map(|k| match k.v {
                KeyValue::Number(n) => (k.t, n),
                KeyValue::Color(_) => panic!("a color track"),
            })
            .collect(),
    )
}

fn drag_with(ws: &mut Workspace, from: Pointer, to: Pointer) {
    ws.pointer_down(from);
    let mid = Pointer {
        x: (from.x + to.x) / 2.0,
        y: (from.y + to.y) / 2.0,
        ..to
    };
    ws.pointer_move(mid);
    ws.pointer_move(to);
    ws.pointer_up(to);
}

fn drag(ws: &mut Workspace, from: [f32; 2], to: [f32; 2]) {
    drag_with(ws, Pointer::at(from[0], from[1]), Pointer::at(to[0], to[1]));
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn json(value: &str) -> serde_json::Value {
    serde_json::from_str(value).unwrap()
}

#[test]
fn animate_mode_shows_the_artboards_animation() {
    let mut ws = workspace(TWO_SHAPES);
    assert!(!ws.is_animate());
    ws.set_tool(Tool::Rect);
    ws.set_animate(true);
    assert!(ws.is_animate());
    assert_eq!(ws.tool(), Tool::Select, "drawing tools end");
    let a = animation(&ws);
    assert_eq!(ws.editor.doc().animation(a).unwrap().data.id, "a");
    assert!(
        !ws.editor.can_undo(),
        "choosing an animation is not an edit"
    );
    let (changes, _) = ws.take_changes();
    assert!(changes.mode);

    // The projection shows it at the playhead: r's x is keyed 0 → 20.
    ws.set_time(0.5);
    let r = key(&ws, "r");
    assert!(close(ws.node_matrix(r).unwrap().e, 60.0));
    assert!(ws.take_changes().0.time);

    // Design mode shows base values again.
    ws.set_animate(false);
    assert!(close(ws.node_matrix(r).unwrap().e, 50.0));
    assert_eq!(ws.editor.mode(), EditMode::Design);
}

#[test]
fn an_artboard_without_animations_gets_one() {
    let json = r##"{ "version": 1, "artboards": [{ "id": "ab", "name": "A",
        "width": 100, "height": 100, "nodes": [] }] }"##;
    let mut ws = workspace(json);
    ws.set_animate(true);
    let a = animation(&ws);
    let data = &ws.editor.doc().animation(a).unwrap().data;
    assert_eq!(
        (data.name.as_str(), data.duration, data.fps),
        ("Animation 1", 1.0, Some(60.0))
    );
    assert_eq!(ws.editor.undo_label(), Some("New animation"));
    ws.undo();
    assert_eq!(ws.animation(), None, "nothing to show after undo");
    assert!(ws.is_animate());
}

#[test]
fn dragging_keys_the_position_at_the_playhead() {
    let mut ws = workspace(TWO_SHAPES);
    let e = key(&ws, "e");
    ws.set_animate(true);
    let before = ws.editor.project_json();
    ws.set_time(0.5);
    drag(&mut ws, [150.0, 50.0], [170.0, 60.0]);

    // New tracks start at 0 with the value shown before the drag.
    assert_eq!(
        track(&ws, e, PropPath::X).unwrap(),
        [(0.0, 150.0), (0.5, 170.0)]
    );
    assert_eq!(
        track(&ws, e, PropPath::Y).unwrap(),
        [(0.0, 50.0), (0.5, 60.0)]
    );
    assert_eq!(data(&ws, e).transform.x, 150.0, "base values stay");
    assert!(close(ws.node_matrix(e).unwrap().e, 170.0));
    assert_projections_fresh(&ws.editor);

    // One drag, one undo step.
    assert_eq!(ws.editor.undo_label(), Some("Move"));
    ws.undo();
    assert_eq!(ws.editor.project_json(), before);
    assert!(close(ws.node_matrix(e).unwrap().e, 150.0));
    assert!(!ws.editor.can_undo());
}

#[test]
fn drag_updates_patch_the_projection_without_rebuilding() {
    let mut ws = workspace(TWO_SHAPES);
    let r = key(&ws, "r");
    let artboard = ws.editor.doc().node(r).unwrap().artboard;
    ws.set_animate(true);
    ws.set_time(0.5);
    let revision = ws.editor.projection(artboard).unwrap().revision();
    // Ctrl selects the rect inside its group; Shift keeps the drag
    // horizontal, so only the existing x track changes.
    let press = Pointer {
        ctrl: true,
        shift: true,
        ..Pointer::at(60.0, 5.0)
    };
    ws.pointer_down(press);
    for i in 1..=5 {
        ws.pointer_move(Pointer {
            x: 60.0 + 4.0 * i as f32,
            y: 6.0,
            ..press
        });
        assert_projections_fresh(&ws.editor);
    }
    ws.pointer_up(Pointer {
        x: 80.0,
        y: 6.0,
        ..press
    });
    assert_eq!(
        ws.editor.projection(artboard).unwrap().revision(),
        revision,
        "no rebuild while keying an animated property"
    );
    assert_eq!(
        track(&ws, r, PropPath::X).unwrap(),
        [(0.0, 0.0), (0.5, 30.0), (1.0, 20.0)]
    );
    assert!(track(&ws, r, PropPath::Y).is_none());
}

#[test]
fn a_key_at_the_playhead_keeps_its_id_and_ease() {
    let mut ws = workspace(TWO_SHAPES);
    let r = key(&ws, "r");
    ws.set_animate(true);
    let a = animation(&ws);
    ws.editor
        .apply("Ease", |tx| {
            tx.set_key(a, r, PropPath::X, 1.0, KeyValue::Number(20.0), Ease::Hold)
        })
        .unwrap();
    let id = ws.editor.doc().track_keys(a, r, PropPath::X).unwrap()[1].id;
    ws.set_time(1.0);
    let mut d = ws.editor.shown_data(r);
    d.transform.x = 35.0;
    ws.apply("Edit", |tx| tx.set_node(r, d)).unwrap();
    let keys = ws.editor.doc().track_keys(a, r, PropPath::X).unwrap();
    assert_eq!(keys.len(), 2);
    assert_eq!((keys[1].id, keys[1].ease), (id, Ease::Hold));
    assert_eq!(keys[1].v, KeyValue::Number(35.0));
}

#[test]
fn resizing_in_animate_mode_keys_scale() {
    let mut ws = workspace(TWO_SHAPES);
    let e = key(&ws, "e");
    ws.set_animate(true);
    ws.editor.select(Selection::nodes(vec![e]));
    // The right edge handle of the 30 x 30 ellipse at (150, 50).
    drag(&mut ws, [165.0, 50.0], [195.0, 50.0]);
    assert_eq!(ws.editor.undo_label(), Some("Resize"));
    assert_eq!(
        data(&ws, e).geometry,
        Geometry::Ellipse { w: 30.0, h: 30.0 },
        "size is not animatable"
    );
    // At time 0 a new track gets one key.
    assert_eq!(track(&ws, e, PropPath::ScaleX).unwrap(), [(0.0, 2.0)]);
    assert_eq!(track(&ws, e, PropPath::X).unwrap(), [(0.0, 165.0)]);
    assert!(track(&ws, e, PropPath::ScaleY).is_none());
}

#[test]
fn structure_edits_are_refused_in_animate_mode() {
    let mut ws = workspace(TWO_SHAPES);
    let e = key(&ws, "e");
    let ek = json::key_string(e);
    ws.set_animate(true);
    let before = ws.editor.project_json();

    ws.editor.select(Selection::nodes(vec![e]));
    ws.delete_selection();
    assert_eq!(
        ws.take_status().as_deref(),
        Some("Switch to Design mode to delete layers.")
    );
    let err = ws
        .apply_json(
            &format!(r#"[{{ "type": "group", "nodes": ["{ek}"] }}]"#),
            None,
        )
        .unwrap_err();
    assert_eq!(err.to_string(), "Switch to Design mode to group layers.");
    let err = ws
        .apply_json(
            &format!(r#"[{{ "type": "setNode", "node": "{ek}", "patch": {{ "w": 5 }} }}]"#),
            None,
        )
        .unwrap_err();
    assert!(
        err.to_string()
            .starts_with("Size and shape aren't animatable")
    );
    ws.set_tool(Tool::Pen);
    assert_eq!(ws.tool(), Tool::Select);
    assert_eq!(ws.editor.project_json(), before);

    // Name, hidden and locked still change the base.
    ws.apply_json(
        &format!(r#"[{{ "type": "setNode", "node": "{ek}", "patch": {{ "name": "Ball", "locked": true }} }}]"#),
        None,
    )
    .unwrap();
    let d = data(&ws, e);
    assert_eq!((d.name.as_deref(), d.locked), (Some("Ball"), true));
}

#[test]
fn inspector_edits_key_and_the_node_query_shows_the_playhead() {
    let mut ws = workspace(TWO_SHAPES);
    let e = key(&ws, "e");
    let ek = json::key_string(e);
    ws.set_animate(true);
    ws.set_time(0.25);
    ws.apply_json(
        &format!(
            r#"[{{ "type": "setNode", "node": "{ek}", "patch": {{ "x": 100, "opacity": 0.5 }} }}]"#
        ),
        None,
    )
    .unwrap();
    assert_eq!(
        track(&ws, e, PropPath::X).unwrap(),
        [(0.0, 150.0), (0.25, 100.0)]
    );
    // 0.125 s is frame 7.5: the playhead lands on frame 8.
    ws.set_time(0.125);
    assert!(close(ws.time(), 8.0 / 60.0));
    ws.set_time(0.25);
    let node = json(&ws.node_json(&ek));
    assert_eq!(node["x"], 100.0);
    assert_eq!(node["opacity"], 0.5);
    assert_eq!(node["keyState"]["x"], "key");

    ws.set_time(8.0 / 60.0);
    let node = json(&ws.node_json(&ek));
    // Frame 8 of 15 between the keys.
    let x = node["x"].as_f64().unwrap() as f32;
    assert!(close(x, 150.0 - 50.0 * 8.0 / 15.0), "{x}");
    assert_eq!(node["keyState"]["x"], "track");
    assert_eq!(node["keyState"]["y"], serde_json::Value::Null);

    // The animate query.
    let state = json(&ws.animate_json());
    assert_eq!(state["on"], true);
    assert!(close(state["time"].as_f64().unwrap() as f32, 8.0 / 60.0));
    assert_eq!(state["fps"], 60.0);
}

#[test]
fn key_toggles_eases_and_deletes() {
    let mut ws = workspace(TWO_SHAPES);
    let e = key(&ws, "e");
    let ek = json::key_string(e);
    ws.set_animate(true);
    ws.set_time(0.5);
    let toggle = format!(r#"[{{ "type": "toggleKey", "node": "{ek}", "prop": "opacity" }}]"#);
    ws.apply_json(&toggle, None).unwrap();
    assert_eq!(track(&ws, e, PropPath::Opacity).unwrap(), [(0.5, 1.0)]);
    let selected = json(&ws.selected_keys_json());
    let id = selected[0].as_str().unwrap().to_owned();

    ws.apply_json(
        &format!(r#"[{{ "type": "setEase", "keys": ["{id}"], "ease": [0.42, 0, 0.58, 1] }}]"#),
        None,
    )
    .unwrap();
    let keys = ws
        .editor
        .doc()
        .track_keys(animation(&ws), e, PropPath::Opacity)
        .unwrap();
    assert_eq!(keys[0].ease, Ease::Cubic([0.42, 0.0, 0.58, 1.0]));

    // Toggling again removes the key (and the track it leaves empty).
    ws.apply_json(&toggle, None).unwrap();
    assert!(track(&ws, e, PropPath::Opacity).is_none());
    ws.undo();
    ws.undo();
    ws.undo();
    assert!(!ws.editor.can_undo());

    // Delete removes selected keys before nodes.
    ws.apply_json(&toggle, None).unwrap();
    ws.editor.select(Selection {
        nodes: vec![e],
        ..ws.editor.selection().clone()
    });
    ws.delete_selection();
    assert!(track(&ws, e, PropPath::Opacity).is_none());
    assert!(ws.editor.doc().is_live_node(e));
}

#[test]
fn playback_follows_the_loop_mode() {
    let mut ws = workspace(TWO_SHAPES);
    let r = key(&ws, "r");
    ws.set_animate(true);
    ws.play();
    assert!(ws.is_playing());
    assert!(ws.advance(0.3));
    assert!(close(ws.time(), 0.3));
    assert!(close(ws.node_matrix(r).unwrap().e, 56.0));
    assert!(ws.advance(0.9), "a loop keeps playing");
    assert!(close(ws.time(), 0.2));
    ws.pause();
    assert!(!ws.is_playing());
    assert!(
        close(ws.time() * 60.0, (ws.time() * 60.0).round()),
        "on a frame"
    );

    // One-shot: stops at the end; Play at the end starts over.
    let a = json::key_string(animation(&ws));
    ws.apply_json(
        &format!(r#"[{{ "type": "setAnimation", "animation": "{a}", "patch": {{ "loop": "oneShot" }} }}]"#),
        None,
    )
    .unwrap();
    ws.play();
    assert!(!ws.advance(2.0));
    assert!(!ws.is_playing());
    assert_eq!(ws.time(), 1.0);
    ws.play();
    assert!(ws.advance(0.1));
    assert!(close(ws.time(), 0.1));

    // Any edit pauses first.
    ws.nudge([1.0, 0.0]);
    assert!(!ws.is_playing());
}

#[test]
fn scrubbing_and_stepping_land_on_frames() {
    let mut ws = workspace(TWO_SHAPES);
    ws.set_animate(true);
    ws.set_time(0.123);
    assert!(close(ws.time(), 7.0 / 60.0));
    ws.step(3);
    assert!(close(ws.time(), 10.0 / 60.0));
    ws.go_to_end();
    assert_eq!(ws.time(), 1.0);
    ws.step(1);
    assert_eq!(ws.time(), 1.0, "clamped to the duration");
    ws.go_to_start();
    assert_eq!(ws.time(), 0.0);
}

#[test]
fn new_animations_are_shown_and_follow_the_active_artboard() {
    let mut ws = workspace(TWO_SHAPES);
    ws.set_animate(true);
    let first = animation(&ws);
    let artboard = json::key_string(ws.editor.doc().meta.active_artboard.unwrap());
    ws.apply_json(
        &format!(r#"[{{ "type": "addAnimation", "artboard": "{artboard}" }}]"#),
        None,
    )
    .unwrap();
    let second = animation(&ws);
    assert_ne!(first, second);
    assert_eq!(
        ws.editor.doc().animation(second).unwrap().data.name,
        "Animation 1"
    );
    ws.choose_animation(first);
    assert_eq!(animation(&ws), first);
    // Undoing the new animation while showing it falls back to another.
    ws.choose_animation(second);
    ws.undo();
    ws.take_changes();
    assert_eq!(animation(&ws), first);
}
