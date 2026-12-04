//! Milestone 6 timeline: rows, the lanes' display list (text golden), and
//! scripted pointer sequences on the lanes checked against the document
//! and undo.

mod common;

use animate_editor::*;
use common::{TWO_SHAPES, assert_projections_fresh};

/// TWO_SHAPES in Animate mode with lanes 424 x 120 px: fitted, time 0 is
/// at x = 12 and 1 s (the duration) at x = 412, so 400 px per second. Rows:
/// `r` (y 24..48), `r.x` (48..72), `r.fills.0.color` (72..96).
fn workspace() -> Workspace {
    let mut ws = Workspace::new(Editor::open(TWO_SHAPES).unwrap());
    ws.set_viewport(400.0, 300.0);
    ws.set_animate(true);
    ws.set_timeline_size(424.0, 120.0);
    ws.take_changes();
    ws
}

const X_ROW: f32 = 60.0;
const COLOR_ROW: f32 = 84.0;
const NODE_ROW: f32 = 36.0;

fn x_of(t: f32) -> f32 {
    12.0 + 400.0 * t
}

fn key(ws: &Workspace, id: &str) -> NodeKey {
    let doc = ws.editor.doc();
    doc.artboards()
        .flat_map(|(k, _)| doc.preorder(k))
        .find(|&k| doc.node(k).unwrap().data.id == id)
        .unwrap()
}

fn animation(ws: &Workspace) -> AnimationKey {
    ws.animation().unwrap()
}

fn keys(ws: &Workspace, node: &str, prop: PropPath) -> Vec<Key> {
    let node = key(ws, node);
    ws.editor
        .doc()
        .track_keys(animation(ws), node, prop)
        .unwrap_or_default()
        .to_vec()
}

fn times(ws: &Workspace, node: &str, prop: PropPath) -> Vec<f32> {
    keys(ws, node, prop).iter().map(|k| k.t).collect()
}

fn at(x: f32, y: f32) -> Pointer {
    Pointer::at(x, y)
}

fn click(ws: &mut Workspace, p: Pointer) {
    ws.timeline_pointer_down(p);
    ws.timeline_pointer_up(p);
}

fn drag(ws: &mut Workspace, from: Pointer, to: Pointer) {
    ws.timeline_pointer_down(from);
    let mid = Pointer {
        x: (from.x + to.x) / 2.0,
        y: (from.y + to.y) / 2.0,
        ..to
    };
    ws.timeline_pointer_move(mid);
    ws.timeline_pointer_move(to);
    ws.timeline_pointer_up(to);
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn rows_list_animated_layers_and_their_tracks() {
    let mut ws = workspace();
    let r = key(&ws, "r");
    assert_eq!(
        ws.timeline_rows(),
        [
            TimelineRow {
                node: r,
                prop: None
            },
            TimelineRow {
                node: r,
                prop: Some(PropPath::X)
            },
            TimelineRow {
                node: r,
                prop: Some(PropPath::Color(PaintRef::Fill(0)))
            },
        ]
    );
    let rows: serde_json::Value = serde_json::from_str(&ws.timeline_rows_json()).unwrap();
    assert_eq!(rows[1]["label"], "X");
    assert_eq!(rows[2]["label"], "Fill 1 color");
    assert_eq!(rows[1]["keyHere"], true, "a key at 0");

    ws.set_timeline_expanded(r, false);
    assert_eq!(ws.timeline_rows().len(), 1);
    assert!(ws.take_changes().0.timeline);
}

#[test]
fn lanes_display_list_matches_golden() {
    let mut ws = workspace();
    ws.set_time(0.5);
    click(&mut ws, at(x_of(1.0), X_ROW));
    let golden: String = ws
        .timeline_items()
        .iter()
        .map(|i| format!("{i}\n"))
        .collect();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/timeline.golden");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(path, &golden).unwrap();
    }
    let expected = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert_eq!(golden, expected, "UPDATE_GOLDEN=1 rewrites {path}");
}

#[test]
fn scrubbing_the_ruler_moves_the_playhead_on_frames() {
    let mut ws = workspace();
    ws.timeline_pointer_down(at(x_of(0.25), 10.0));
    assert!(close(ws.time(), 0.25));
    ws.timeline_pointer_move(at(x_of(0.5) + 1.0, 10.0));
    assert!(close(ws.time(), 0.5), "on a frame: {}", ws.time());
    ws.timeline_pointer_move(at(900.0, 10.0));
    assert_eq!(ws.time(), 1.0, "clamped to the end");
    ws.timeline_pointer_up(at(900.0, 10.0));
    assert!(!ws.editor.can_undo(), "scrubbing is not an edit");
}

#[test]
fn clicking_and_shift_clicking_select_keys() {
    let mut ws = workspace();
    let x = keys(&ws, "r", PropPath::X);
    let color = keys(&ws, "r", PropPath::Color(PaintRef::Fill(0)));
    click(&mut ws, at(x_of(1.0) + 3.0, X_ROW));
    assert_eq!(ws.editor.selection().keys, [x[1].id]);
    click(
        &mut ws,
        Pointer {
            shift: true,
            ..at(x_of(0.0), COLOR_ROW)
        },
    );
    assert_eq!(ws.editor.selection().keys, [x[1].id, color[0].id]);
    // Shift-click on a selected key deselects it.
    click(
        &mut ws,
        Pointer {
            shift: true,
            ..at(x_of(1.0), X_ROW)
        },
    );
    assert_eq!(ws.editor.selection().keys, [color[0].id]);
    // A layer row's summary selects every key of the layer at that time.
    click(&mut ws, at(x_of(0.0), NODE_ROW));
    assert_eq!(ws.editor.selection().keys, [x[0].id, color[0].id]);
    // Empty lanes clear the key selection; the node selection stays.
    let e = key(&ws, "e");
    ws.editor.select(Selection {
        nodes: vec![e],
        ..ws.editor.selection().clone()
    });
    click(&mut ws, at(x_of(0.5), X_ROW));
    assert!(ws.editor.selection().keys.is_empty());
    assert_eq!(ws.editor.selection().nodes, [e]);
}

#[test]
fn box_select_takes_keys_inside() {
    let mut ws = workspace();
    let x = keys(&ws, "r", PropPath::X);
    let color = keys(&ws, "r", PropPath::Color(PaintRef::Fill(0)));
    drag(&mut ws, at(x_of(0.5), 50.0), at(x_of(1.0) + 6.0, 95.0));
    assert_eq!(ws.editor.selection().keys, [x[1].id, color[1].id]);
}

#[test]
fn dragging_keys_moves_them_on_frames_as_one_step() {
    let mut ws = workspace();
    let before = ws.editor.project_json();
    let x = keys(&ws, "r", PropPath::X);
    // Select both keys at 1 s, then drag one of them: both move.
    click(&mut ws, at(x_of(1.0), NODE_ROW));
    drag(&mut ws, at(x_of(1.0), X_ROW), at(x_of(0.75) + 1.0, X_ROW));
    assert_eq!(times(&ws, "r", PropPath::X), [0.0, 0.75]);
    assert_eq!(
        times(&ws, "r", PropPath::Color(PaintRef::Fill(0))),
        [0.0, 0.75]
    );
    assert_eq!(
        keys(&ws, "r", PropPath::X)[1].id,
        x[1].id,
        "keys keep their IDs"
    );
    assert_eq!(ws.editor.undo_label(), Some("Move keys"));
    assert_projections_fresh(&ws.editor);
    ws.undo();
    assert_eq!(ws.editor.project_json(), before);
    assert!(!ws.editor.can_undo());

    // Ctrl turns frame snapping off.
    drag(
        &mut ws,
        at(x_of(1.0), X_ROW),
        Pointer {
            ctrl: true,
            ..at(x_of(0.75) + 1.0, X_ROW)
        },
    );
    assert!(close(times(&ws, "r", PropPath::X)[1], 0.7525));
}

#[test]
fn a_dropped_key_replaces_a_key_at_its_time() {
    let mut ws = workspace();
    let before = ws.editor.project_json();
    let x = keys(&ws, "r", PropPath::X);
    ws.timeline_pointer_down(at(x_of(1.0), X_ROW));
    // Passing over the other key does not remove it: each update starts
    // from the state before the drag.
    ws.timeline_pointer_move(at(x_of(0.0), X_ROW));
    ws.timeline_pointer_move(at(x_of(0.5), X_ROW));
    assert_eq!(times(&ws, "r", PropPath::X), [0.0, 0.5]);
    ws.timeline_pointer_move(at(x_of(0.0), X_ROW));
    ws.timeline_pointer_up(at(x_of(0.0), X_ROW));
    let after = keys(&ws, "r", PropPath::X);
    assert_eq!(after.len(), 1);
    assert_eq!((after[0].id, after[0].v), (x[1].id, KeyValue::Number(20.0)));
    ws.undo();
    assert_eq!(ws.editor.project_json(), before);
}

#[test]
fn escape_cancels_a_key_drag() {
    let mut ws = workspace();
    let before = ws.editor.project_json();
    ws.timeline_pointer_down(at(x_of(1.0), X_ROW));
    ws.timeline_pointer_move(at(x_of(0.5), X_ROW));
    ws.escape();
    assert_eq!(ws.editor.project_json(), before);
    assert!(!ws.editor.can_undo());
}

#[test]
fn copy_and_paste_across_layers_and_times() {
    let mut ws = workspace();
    let e = key(&ws, "e");
    click(&mut ws, at(x_of(0.0), X_ROW));
    click(
        &mut ws,
        Pointer {
            shift: true,
            ..at(x_of(1.0), X_ROW)
        },
    );
    assert_eq!(ws.copy_keys(), 2);

    // One source layer, one other layer selected: pasted onto it, starting
    // at the playhead.
    ws.editor.select(Selection::nodes(vec![e]));
    ws.set_time(0.25);
    ws.paste_keys();
    let pasted = ws
        .editor
        .doc()
        .track_keys(animation(&ws), e, PropPath::X)
        .unwrap()
        .to_vec();
    assert_eq!(
        pasted.iter().map(|k| (k.t, k.v)).collect::<Vec<_>>(),
        [
            (0.25, KeyValue::Number(0.0)),
            (1.25, KeyValue::Number(20.0))
        ]
    );
    assert_eq!(
        ws.editor.selection().keys,
        pasted.iter().map(|k| k.id).collect::<Vec<_>>()
    );
    assert_eq!(ws.editor.undo_label(), Some("Paste keys"));

    // Nothing selected: back onto the source layer, replacing the key there.
    ws.editor.select(Selection::default());
    ws.set_time(0.0);
    ws.paste_keys();
    assert_eq!(times(&ws, "r", PropPath::X), [0.0, 1.0]);
    assert_projections_fresh(&ws.editor);
}

#[test]
fn clicking_a_key_selects_its_layer_so_a_paste_goes_back_there() {
    let mut ws = workspace();
    let (r, e) = (key(&ws, "r"), key(&ws, "e"));
    // Another layer is selected when a key of `r` is clicked.
    ws.editor.select(Selection::nodes(vec![e]));
    click(&mut ws, at(x_of(1.0), X_ROW));
    assert_eq!(ws.editor.selection().nodes, [r]);
    assert_eq!(ws.copy(), Some(("keys", 1)));
    // Move the playhead (the ruler) and paste: onto `r`, not `e`.
    click(&mut ws, at(x_of(0.5), 10.0));
    ws.paste();
    assert_eq!(times(&ws, "r", PropPath::X), [0.0, 0.5, 1.0]);
    assert!(
        ws.editor
            .doc()
            .track_keys(animation(&ws), e, PropPath::X)
            .is_none()
    );
    // A click on an empty lane spot keeps the layers.
    click(&mut ws, at(x_of(0.75), X_ROW));
    assert!(ws.editor.selection().keys.is_empty());
    assert_eq!(ws.editor.selection().nodes, [r]);
}

#[test]
fn double_click_selects_the_key_and_moves_the_playhead() {
    let mut ws = workspace();
    let (r, e) = (key(&ws, "r"), key(&ws, "e"));
    ws.editor.select(Selection::nodes(vec![e]));
    assert!(
        !ws.timeline_double_click(at(x_of(0.5), X_ROW)),
        "no key there"
    );
    assert!(ws.timeline_double_click(at(x_of(1.0), X_ROW)));
    let x = keys(&ws, "r", PropPath::X);
    assert_eq!(ws.editor.selection().keys, [x[1].id]);
    assert_eq!(ws.editor.selection().nodes, [r]);
    assert!(close(ws.time(), 1.0));
    assert!(!ws.editor.can_undo(), "not an edit");

    let info: serde_json::Value = serde_json::from_str(&ws.key_info_json()).unwrap();
    assert_eq!(info["keys"], 1);
    assert_eq!(info["frame"], 60.0);
    assert_eq!(info["kind"], "number");
    assert_eq!(info["value"], 20.0);
    assert_eq!(info["prop"], "X");
    assert_eq!(info["path"], "x");
    assert_eq!(
        info["layer"],
        serde_json::json!({ "name": null, "type": "rect", "id": "r" })
    );
}

#[test]
fn the_key_panel_moves_keys_and_sets_values() {
    let mut ws = workspace();
    let a = json::key_string(animation(&ws));
    let x = keys(&ws, "r", PropPath::X);
    let color = keys(&ws, "r", PropPath::Color(PaintRef::Fill(0)));
    let id = |k: &Key| json::key_id_string(k.id);
    let set = |ws: &mut Workspace, body: String| {
        ws.apply_json(&format!("[{{ \"type\": \"setKeys\", {body} }}]"), None)
    };
    // Frame 30 and a new value in one step.
    set(
        &mut ws,
        format!(
            r#""keys": ["{}"], "animation": "{a}", "frame": 30, "value": 12"#,
            id(&x[1])
        ),
    )
    .unwrap();
    let moved = keys(&ws, "r", PropPath::X);
    assert_eq!((moved[1].t, moved[1].v), (0.5, KeyValue::Number(12.0)));
    assert_eq!(moved[1].id, x[1].id);
    assert_eq!(ws.editor.undo_label(), Some("Edit keys"));
    // A color key takes a hex value; a number is refused.
    set(
        &mut ws,
        format!(
            r##""keys": ["{}"], "animation": "{a}", "value": "#00FF00""##,
            id(&color[0])
        ),
    )
    .unwrap();
    assert_eq!(
        keys(&ws, "r", PropPath::Color(PaintRef::Fill(0)))[0].v,
        KeyValue::Color(Rgba8([0, 255, 0, 255]))
    );
    assert!(
        set(
            &mut ws,
            format!(
                r#""keys": ["{}"], "animation": "{a}", "value": 3"#,
                id(&color[0])
            ),
        )
        .is_err()
    );
    // Keys at different times cannot share a frame.
    let x = keys(&ws, "r", PropPath::X);
    let err = set(
        &mut ws,
        format!(
            r#""keys": ["{}", "{}"], "animation": "{a}", "frame": 10"#,
            id(&x[0]),
            id(&x[1])
        ),
    )
    .unwrap_err();
    assert_eq!(err.to_string(), "The keys are at different times.");
    assert_projections_fresh(&ws.editor);
}

#[test]
fn right_click_selects_the_key_for_the_menu() {
    let mut ws = workspace();
    let x = keys(&ws, "r", PropPath::X);
    assert!(!ws.timeline_context_menu(at(x_of(0.5), X_ROW)));
    assert!(ws.timeline_context_menu(at(x_of(1.0), X_ROW)));
    assert_eq!(ws.editor.selection().keys, [x[1].id]);
    // Interpolation from the menu.
    ws.apply("Change interpolation", |tx| {
        tx.set_ease(&[x[1].id], Ease::Hold)
    })
    .unwrap();
    assert_eq!(keys(&ws, "r", PropPath::X)[1].ease, Ease::Hold);
}

#[test]
fn zooming_keeps_the_time_under_the_pointer() {
    let mut ws = workspace();
    let anchor = ws.timeline_time(212.0);
    ws.timeline_wheel(0.0, -100.0, true, 212.0);
    assert!(close(ws.timeline_time(212.0), anchor));
    assert!(ws.timeline_x(1.0) > x_of(1.0), "zoomed in");
}
