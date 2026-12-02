//! Milestone 7 curve editor: the shown tracks, the graph's display list
//! (text golden), and scripted pointer sequences on the curves canvas
//! checked against the document and undo.

mod common;

use animate_editor::*;
use common::assert_projections_fresh;

/// `r.x`: 0 â†’ 20 eased in-out (0â€“0.5 s), held at 20 (0.5â€“0.75 s), then 10
/// â†’ 10 flat and linear (0.75â€“1 s). `r.y`: 0 â†’ 10 linear. A color track.
const GRAPH: &str = r##"{ "version": 1, "artboards": [{
    "id": "ab", "name": "Main", "width": 200, "height": 100, "background": "#FFFFFF",
    "nodes": [
      { "id": "r", "type": "rect", "w": 40, "h": 20,
        "fills": [{ "type": "solid", "color": "#FF0000" }] },
      { "id": "e", "type": "ellipse", "w": 10, "h": 10 }
    ],
    "animations": [{ "id": "a", "name": "move", "duration": 1, "loop": "loop",
      "tracks": [
        { "node": "r", "prop": "x", "keys": [
          { "t": 0, "v": 0, "ease": [0.42, 0, 0.58, 1] },
          { "t": 0.5, "v": 20, "ease": "hold" },
          { "t": 0.75, "v": 10 },
          { "t": 1, "v": 10 } ] },
        { "node": "r", "prop": "y", "keys": [{ "t": 0, "v": 0 }, { "t": 1, "v": 16 }] },
        { "node": "r", "prop": "fills.0.color", "keys": [{ "t": 0, "v": "#FF0000" }, { "t": 1, "v": "#0000FF" }] }
      ] }]
  }] }"##;

/// GRAPH in Animate mode with `r` selected; lanes 424 px wide (400 px per
/// second, time 0 at x = 12) and curves 424 x 264 px. Fitted values: x and
/// y span 0â€“20, and the flat segment adds its box's 48 px above the 16 px
/// padding, so 8 px per unit with 28 at the ruler's bottom edge (y = 24).
fn workspace() -> Workspace {
    let mut ws = Workspace::new(Editor::open(GRAPH).unwrap());
    ws.set_viewport(400.0, 300.0);
    ws.set_animate(true);
    ws.set_timeline_size(424.0, 120.0);
    ws.set_curves_size(424.0, 264.0);
    let r = node(&ws, "r");
    ws.editor.select(Selection::nodes(vec![r]));
    ws.curves_items();
    ws.take_changes();
    ws
}

fn x_of(t: f32) -> f32 {
    12.0 + 400.0 * t
}

fn y_of(v: f32) -> f32 {
    24.0 + (28.0 - v) * 8.0
}

fn node(ws: &Workspace, id: &str) -> NodeKey {
    let doc = ws.editor.doc();
    doc.artboards()
        .flat_map(|(k, _)| doc.preorder(k))
        .find(|&k| doc.node(k).unwrap().data.id == id)
        .unwrap()
}

fn keys(ws: &Workspace, prop: PropPath) -> Vec<Key> {
    let r = node(ws, "r");
    ws.editor
        .doc()
        .track_keys(ws.animation().unwrap(), r, prop)
        .unwrap_or_default()
        .to_vec()
}

fn select_keys(ws: &mut Workspace, ids: Vec<KeyId>) {
    let selection = Selection {
        keys: ids,
        ..ws.editor.selection().clone()
    };
    ws.editor.select(selection);
}

fn at(x: f32, y: f32) -> Pointer {
    Pointer::at(x, y)
}

fn drag(ws: &mut Workspace, from: Pointer, to: Pointer) {
    ws.curves_pointer_down(from);
    let mid = Pointer {
        x: (from.x + to.x) / 2.0,
        y: (from.y + to.y) / 2.0,
        ..to
    };
    ws.curves_pointer_move(mid);
    ws.curves_pointer_move(to);
    ws.curves_pointer_up(to);
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn close_ease(ease: Ease, want: [f32; 4]) -> bool {
    matches!(ease, Ease::Cubic(p) if p.iter().zip(want).all(|(a, b)| close(*a, b)))
}

#[test]
fn shown_tracks_follow_the_pick_and_the_node_selection() {
    let mut ws = workspace();
    let r = node(&ws, "r");
    let track = |prop| CurveTrack { node: r, prop };
    // The selected layer's number tracks; its color track is left out.
    assert_eq!(
        ws.curve_tracks(),
        (vec![track(PropPath::X), track(PropPath::Y)], 1)
    );
    ws.select_track(r, PropPath::Y, false);
    assert_eq!(ws.curve_tracks().0, [track(PropPath::Y)]);
    assert!(ws.take_changes().0.timeline);
    ws.select_track(r, PropPath::X, true);
    assert_eq!(
        ws.curve_tracks().0,
        [track(PropPath::X), track(PropPath::Y)]
    );
    ws.select_track(r, PropPath::Y, true);
    assert_eq!(ws.curve_tracks().0, [track(PropPath::X)]);
    // Only a color track picked: nothing to draw, one color left out.
    ws.select_track(r, PropPath::Color(PaintRef::Fill(0)), false);
    assert_eq!(ws.curve_tracks(), (vec![], 1));
    // Another node selection drops the pick.
    let e = node(&ws, "e");
    ws.editor.select(Selection::nodes(vec![e]));
    ws.take_changes();
    assert!(!ws.is_track_selected(r, PropPath::Color(PaintRef::Fill(0))));
    assert_eq!(ws.curve_tracks(), (vec![], 0), "e has no tracks");

    let rows: serde_json::Value = serde_json::from_str(&ws.timeline_rows_json()).unwrap();
    assert_eq!(rows[1]["graph"], false);
    ws.editor.select(Selection::nodes(vec![r]));
    ws.take_changes();
    let rows: serde_json::Value = serde_json::from_str(&ws.timeline_rows_json()).unwrap();
    assert_eq!(
        (rows[1]["prop"].as_str(), &rows[1]["graph"]),
        (Some("x"), &true.into())
    );
    assert_eq!(rows[3]["graph"], false, "colors have no curve");
}

#[test]
fn curves_display_list_matches_golden() {
    let mut ws = workspace();
    let x = keys(&ws, PropPath::X);
    // Handles: the eased segment's out handle (key 0) and the flat
    // segment's box (key 3); the held segment ending at key 3 has none.
    select_keys(&mut ws, vec![x[0].id, x[2].id]);
    ws.set_time(0.25);
    let golden: String = ws.curves_items().iter().map(|i| format!("{i}\n")).collect();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/graph.golden");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(path, &golden).unwrap();
    }
    let expected = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert_eq!(golden, expected, "UPDATE_GOLDEN=1 rewrites {path}");

    let handles = |ws: &mut Workspace| {
        ws.curves_items()
            .iter()
            .filter(|i| matches!(i, TimelineItem::Handle { .. }))
            .count()
    };
    assert_eq!(handles(&mut ws), 2);
    // The key at 0.5 s starts a held segment (no handles) and ends the
    // eased one (its in handle).
    select_keys(&mut ws, vec![x[1].id]);
    assert_eq!(handles(&mut ws), 1);
    select_keys(&mut ws, Vec::new());
    assert_eq!(handles(&mut ws), 0);
}

#[test]
fn dragging_a_handle_writes_the_ease_as_one_step() {
    let mut ws = workspace();
    let before = ws.editor.project_json();
    let artboard = ws.editor.doc().artboards().next().unwrap().0;
    let revision = ws.editor.projection(artboard).unwrap().revision();
    let x = keys(&ws, PropPath::X);
    select_keys(&mut ws, vec![x[0].id]);
    // The out handle (0.42, 0) of the segment 0 â†’ 0.5 s, 0 â†’ 20.
    let handle = at(x_of(0.21), y_of(0.0));
    ws.curves_pointer_down(handle);
    ws.curves_pointer_move(at(x_of(0.15), y_of(10.0)));
    // y overshoots (25 is 1.25 of the way to 20); x stays as dragged.
    ws.curves_pointer_move(at(x_of(0.25), y_of(25.0)));
    assert!(close_ease(
        keys(&ws, PropPath::X)[0].ease,
        [0.5, 1.25, 0.58, 1.0]
    ));
    assert_projections_fresh(&ws.editor);
    // x is clamped to the segment.
    ws.curves_pointer_up(at(x_of(0.9), y_of(25.0)));
    assert!(close_ease(
        keys(&ws, PropPath::X)[0].ease,
        [1.0, 1.25, 0.58, 1.0]
    ));
    assert_eq!(
        ws.editor.projection(artboard).unwrap().revision(),
        revision,
        "handle drags patch the projection"
    );
    assert_eq!(ws.editor.undo_label(), Some("Edit curve"));
    assert_eq!(ws.editor.selection().keys, [x[0].id], "the selection stays");
    ws.undo();
    assert_eq!(ws.editor.project_json(), before);
    assert!(!ws.editor.can_undo());

    // The in handle, from the key at 0.5 s.
    select_keys(&mut ws, vec![x[1].id]);
    drag(
        &mut ws,
        at(x_of(0.29), y_of(20.0)),
        at(x_of(0.4), y_of(22.0)),
    );
    assert!(close_ease(
        keys(&ws, PropPath::X)[0].ease,
        [0.42, 0.0, 0.8, 1.1]
    ));
}

#[test]
fn dragging_a_handle_out_of_a_linear_segment_makes_it_cubic() {
    let mut ws = workspace();
    let y = keys(&ws, PropPath::Y);
    select_keys(&mut ws, vec![y[0].id]);
    // Linear: handles on the line at the thirds.
    drag(
        &mut ws,
        at(x_of(1.0 / 3.0), y_of(16.0 / 3.0)),
        at(x_of(0.5), y_of(8.0)),
    );
    assert!(close_ease(
        keys(&ws, PropPath::Y)[0].ease,
        [0.5, 0.5, 2.0 / 3.0, 2.0 / 3.0]
    ));
    assert_projections_fresh(&ws.editor);
}

#[test]
fn flat_segments_are_edited_in_their_box() {
    let mut ws = workspace();
    let x = keys(&ws, PropPath::X);
    select_keys(&mut ws, vec![x[2].id]);
    // The box's bottom edge is the line at 10 (y 168), 48 px tall.
    let line = y_of(10.0);
    drag(
        &mut ws,
        at(x_of(0.75 + 0.25 / 3.0), line - 16.0),
        at(x_of(0.875), line - 72.0),
    );
    assert!(close_ease(
        keys(&ws, PropPath::X)[2].ease,
        [0.5, 1.5, 2.0 / 3.0, 2.0 / 3.0]
    ));
    assert_eq!(
        keys(&ws, PropPath::X)[2].v,
        KeyValue::Number(10.0),
        "values stay"
    );
}

#[test]
fn alt_grabs_a_handle_that_sits_on_its_key() {
    let mut ws = workspace();
    let x = keys(&ws, PropPath::X);
    ws.apply("Ease out", |tx| {
        tx.set_ease(&[x[0].id], Ease::Cubic([0.0, 0.0, 0.58, 1.0]))
    })
    .unwrap();
    select_keys(&mut ws, vec![x[0].id]);
    let key = at(x_of(0.0), y_of(0.0));
    // Without Alt the key wins: a value drag.
    drag(&mut ws, key, at(x_of(0.0), y_of(2.0)));
    assert_eq!(keys(&ws, PropPath::X)[0].v, KeyValue::Number(2.0));
    ws.undo();
    drag(
        &mut ws,
        Pointer { alt: true, ..key },
        at(x_of(0.1), y_of(10.0)),
    );
    let after = keys(&ws, PropPath::X);
    assert_eq!(after[0].v, KeyValue::Number(0.0));
    assert!(close_ease(after[0].ease, [0.2, 0.5, 0.58, 1.0]));
}

#[test]
fn dragging_keys_moves_time_on_frames_and_values() {
    let mut ws = workspace();
    let before = ws.editor.project_json();
    let y = keys(&ws, PropPath::Y);
    drag(
        &mut ws,
        at(x_of(1.0), y_of(16.0)),
        at(x_of(0.9) + 1.0, y_of(18.0)),
    );
    let after = keys(&ws, PropPath::Y);
    assert_eq!(ws.editor.selection().keys, [y[1].id]);
    assert_eq!(after[1].id, y[1].id);
    assert!(close(after[1].t, 0.9), "on a frame: {}", after[1].t);
    assert_eq!(after[1].v, KeyValue::Number(18.0));
    assert_eq!(ws.editor.undo_label(), Some("Move keys"));
    assert_projections_fresh(&ws.editor);
    ws.undo();
    assert_eq!(ws.editor.project_json(), before);

    // Shift keeps the axis the pointer moved along most: here the value.
    drag(
        &mut ws,
        at(x_of(1.0), y_of(16.0)),
        Pointer {
            shift: true,
            ..at(x_of(0.98), y_of(12.0))
        },
    );
    let after = keys(&ws, PropPath::Y);
    assert_eq!((after[1].t, after[1].v), (1.0, KeyValue::Number(12.0)));
    ws.undo();

    // Ctrl turns frame snapping off.
    drag(
        &mut ws,
        at(x_of(1.0), y_of(16.0)),
        Pointer {
            ctrl: true,
            ..at(x_of(0.9) + 1.0, y_of(16.0))
        },
    );
    assert!(close(keys(&ws, PropPath::Y)[1].t, 0.9025));
}

#[test]
fn a_graph_drag_moves_only_the_shown_keys() {
    let mut ws = workspace();
    let r = node(&ws, "r");
    let y = keys(&ws, PropPath::Y);
    let color = keys(&ws, PropPath::Color(PaintRef::Fill(0)));
    select_keys(&mut ws, vec![y[1].id, color[1].id]);
    drag(
        &mut ws,
        at(x_of(1.0), y_of(16.0)),
        at(x_of(0.5), y_of(16.0)),
    );
    assert_eq!(keys(&ws, PropPath::Y)[1].t, 0.5);
    assert_eq!(
        keys(&ws, PropPath::Color(PaintRef::Fill(0)))[1].t,
        1.0,
        "the color track is not in the graph"
    );
    assert_eq!(ws.editor.selection().keys, [y[1].id, color[1].id]);
    // With only Y picked, X keys are not shown, so not moved.
    ws.select_track(r, PropPath::Y, false);
    let x = keys(&ws, PropPath::X);
    select_keys(&mut ws, vec![x[0].id, y[0].id]);
    // The value view refits to the new set of curves.
    ws.curves_items();
    assert!(!close(ws.curves_y(16.0), y_of(16.0)), "refitted");
    let (from, to) = (ws.curves_y(0.0), ws.curves_y(4.0));
    drag(&mut ws, at(x_of(0.0), from), at(x_of(0.0), to));
    assert_eq!(keys(&ws, PropPath::Y)[0].v, KeyValue::Number(4.0));
    assert_eq!(keys(&ws, PropPath::X)[0].v, KeyValue::Number(0.0));
}

#[test]
fn clicks_box_select_and_segments() {
    let mut ws = workspace();
    let x = keys(&ws, PropPath::X);
    let y = keys(&ws, PropPath::Y);
    // A click on a curve selects the keys at both ends of the segment.
    let mid = y_of(8.0);
    ws.curves_pointer_down(at(x_of(0.5), mid));
    ws.curves_pointer_up(at(x_of(0.5), mid));
    assert_eq!(ws.editor.selection().keys, [y[0].id, y[1].id]);
    // Shift-click toggles a key.
    let shift = |p: Pointer| Pointer { shift: true, ..p };
    ws.curves_pointer_down(shift(at(x_of(0.75), y_of(10.0))));
    ws.curves_pointer_up(shift(at(x_of(0.75), y_of(10.0))));
    assert_eq!(ws.editor.selection().keys, [y[0].id, y[1].id, x[2].id]);
    // Empty space clears; a box selects the keys inside.
    ws.curves_pointer_down(at(x_of(0.6), y_of(26.0)));
    ws.curves_pointer_up(at(x_of(0.6), y_of(26.0)));
    assert!(ws.editor.selection().keys.is_empty());
    drag(
        &mut ws,
        at(x_of(0.4), y_of(21.0)),
        at(x_of(1.0) + 5.0, y_of(9.0)),
    );
    assert_eq!(
        ws.editor.selection().keys,
        [x[1].id, x[2].id, x[3].id, y[1].id]
    );
    assert!(!ws.editor.can_undo(), "selecting is not an edit");
}

#[test]
fn escape_cancels_a_handle_drag() {
    let mut ws = workspace();
    let before = ws.editor.project_json();
    let x = keys(&ws, PropPath::X);
    select_keys(&mut ws, vec![x[0].id]);
    ws.curves_pointer_down(at(x_of(0.21), y_of(0.0)));
    ws.curves_pointer_move(at(x_of(0.3), y_of(15.0)));
    assert_ne!(ws.editor.project_json(), before);
    ws.escape();
    assert_eq!(ws.editor.project_json(), before);
    assert!(!ws.editor.can_undo());
}

#[test]
fn right_click_selects_for_the_menu() {
    let mut ws = workspace();
    let y = keys(&ws, PropPath::Y);
    assert!(!ws.curves_context_menu(at(x_of(0.6), y_of(26.0))));
    let mid = y_of(8.0);
    assert!(ws.curves_context_menu(at(x_of(0.5), mid)));
    assert_eq!(ws.editor.selection().keys, [y[0].id, y[1].id]);
}

#[test]
fn view_zooms_pans_and_fits() {
    let mut ws = workspace();
    // Alt+wheel zooms values around the pointer.
    let anchor = ws.curves_value(150.0);
    ws.curves_wheel(
        0.0,
        -100.0,
        Pointer {
            alt: true,
            ..at(100.0, 150.0)
        },
    );
    assert!(close(ws.curves_value(150.0), anchor));
    assert!(ws.curves_y(20.0) < y_of(20.0), "zoomed in");
    // The wheel pans values.
    let v = ws.curves_value(100.0);
    ws.curves_wheel(0.0, 80.0, at(100.0, 100.0));
    assert!(close(
        ws.curves_value(100.0),
        v - 80.0 / 8.0 / (1.0f32).exp()
    ));
    // Fit frames the values again.
    ws.fit_curves();
    assert!(close(ws.curves_y(0.0), y_of(0.0)));
    // Ctrl+wheel zooms time, shared with the lanes.
    let t = ws.timeline_time(212.0);
    ws.curves_wheel(
        0.0,
        -100.0,
        Pointer {
            ctrl: true,
            ..at(212.0, 100.0)
        },
    );
    assert!(close(ws.timeline_time(212.0), t));
    assert!(ws.timeline_x(1.0) > x_of(1.0), "the lanes zoomed too");
    // Panning with the middle button moves values and time.
    let (v, t) = (ws.curves_value(100.0), ws.timeline_time(100.0));
    let middle = |p: Pointer| Pointer { middle: true, ..p };
    ws.curves_pointer_down(middle(at(200.0, 100.0)));
    ws.curves_pointer_move(middle(at(180.0, 120.0)));
    ws.curves_pointer_up(middle(at(180.0, 120.0)));
    assert!(ws.curves_value(100.0) > v);
    assert!(ws.timeline_time(100.0) > t);
    assert!(!ws.editor.can_undo());
}

#[test]
fn ease_queries_for_the_interpolation_panel() {
    let mut ws = workspace();
    let x = keys(&ws, PropPath::X);
    let y = keys(&ws, PropPath::Y);
    let info = |ws: &Workspace| -> serde_json::Value {
        serde_json::from_str(&ws.key_ease_json()).unwrap()
    };
    assert_eq!(info(&ws)["keys"], 0);
    select_keys(&mut ws, vec![x[0].id]);
    let v = info(&ws);
    assert_eq!(
        (&v["segments"], &v["preset"], &v["mixed"]),
        (&1.into(), &"ease-in-out".into(), &false.into())
    );
    assert_eq!(v["ease"], serde_json::json!([0.42, 0.0, 0.58, 1.0]));
    select_keys(&mut ws, vec![x[0].id, y[0].id]);
    let v = info(&ws);
    assert_eq!(
        (&v["mixed"], &v["ease"]),
        (&true.into(), &serde_json::Value::Null)
    );
    // The last key of a track starts no segment.
    select_keys(&mut ws, vec![y[1].id]);
    assert_eq!(
        (info(&ws)["keys"].as_u64(), info(&ws)["segments"].as_u64()),
        (Some(1), Some(0))
    );

    let presets: serde_json::Value = serde_json::from_str(&json::ease_presets_json()).unwrap();
    assert_eq!(presets.as_array().unwrap().len(), 30);
    assert_eq!(presets[0]["ease"], "hold");
    assert_eq!(presets[29]["family"], "Circ");

    let tracks: serde_json::Value = serde_json::from_str(&ws.curve_tracks_json()).unwrap();
    assert_eq!(tracks["colors"], 1);
    assert_eq!(tracks["tracks"][0]["role"], "curve-x");
    assert_eq!(tracks["tracks"][1]["label"], "Y");
}
