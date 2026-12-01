//! Canvas tools: hit testing, selection rules, move, resize, rotate,
//! marquee, keyboard commands and the overlay, driven by pointer events.

mod common;

use animate_editor::*;
use common::{TWO_SHAPES, assert_projections_fresh};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

/// TWO_SHAPES at zoom 1 with the canvas origin at the screen's top-left:
/// group `g` at (50, 0) holding rect `r` (40 x 20, centered); ellipse `e`
/// (30 x 30) at (150, 50).
/// Snapping is off unless a test turns it on.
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

fn data(ws: &Workspace, id: &str) -> NodeData {
    ws.editor.doc().node(key(ws, id)).unwrap().data.clone()
}

fn drag(ws: &mut Workspace, from: [f32; 2], to: [f32; 2], shift: bool) {
    let p = |[x, y]: [f32; 2]| Pointer {
        shift,
        ..Pointer::at(x, y)
    };
    ws.pointer_down(p(from));
    let mid = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
    ws.pointer_move(p(mid));
    ws.pointer_move(p(to));
    ws.pointer_up(p(to));
}

fn click(ws: &mut Workspace, at: [f32; 2], ctrl: bool) {
    let p = Pointer {
        ctrl,
        ..Pointer::at(at[0], at[1])
    };
    ws.pointer_down(p);
    ws.pointer_up(p);
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn clicks_select_top_level_then_within_context() {
    let mut ws = workspace(TWO_SHAPES);
    let (g, r, e) = (key(&ws, "g"), key(&ws, "r"), key(&ws, "e"));
    click(&mut ws, [150.0, 50.0], false);
    assert_eq!(ws.editor.selection().nodes, [e]);
    click(&mut ws, [50.0, 5.0], false);
    assert_eq!(ws.editor.selection().nodes, [g], "top-level group first");
    // Away from the group's handles (corners and edge midpoints of 30..70,
    // -10..10).
    click(&mut ws, [40.0, 3.0], true);
    assert_eq!(ws.editor.selection().nodes, [r], "ctrl selects the leaf");
    click(&mut ws, [45.0, 3.0], false);
    assert_eq!(ws.editor.selection().nodes, [r], "stays in the group");
    ws.escape();
    assert_eq!(
        ws.editor.selection().nodes,
        [g],
        "escape selects the parent"
    );
    click(&mut ws, [100.0, 80.0], false);
    assert!(ws.editor.selection().nodes.is_empty(), "empty space clears");
    // Outside every artboard (the rect pokes out above y = 0): no hit.
    assert_eq!(ws.hit_leaf([50.0, -5.0]), None);
}

#[test]
fn shift_click_toggles() {
    let mut ws = workspace(TWO_SHAPES);
    let (g, e) = (key(&ws, "g"), key(&ws, "e"));
    let shift = |x, y| Pointer {
        shift: true,
        ..Pointer::at(x, y)
    };
    click(&mut ws, [150.0, 50.0], false);
    ws.pointer_down(shift(50.0, 5.0));
    ws.pointer_up(shift(50.0, 5.0));
    assert_eq!(ws.editor.selection().nodes, [e, g]);
    ws.pointer_down(shift(150.0, 50.0));
    ws.pointer_up(shift(150.0, 50.0));
    assert_eq!(ws.editor.selection().nodes, [g]);
    // Shift-dragging a selected node moves it and keeps it selected.
    drag(&mut ws, [150.0, 50.0], [150.0, 60.0], false);
    drag(&mut ws, [150.0, 60.0], [170.0, 61.0], true);
    assert_eq!(ws.editor.selection().nodes, [e]);
    let t = data(&ws, "e").transform;
    assert_eq!((t.x, t.y), (170.0, 60.0));
}

#[test]
fn drag_moves_as_one_undo_step() {
    let mut ws = workspace(TWO_SHAPES);
    drag(&mut ws, [150.0, 50.0], [160.0, 70.0], false);
    let t = data(&ws, "e").transform;
    assert_eq!((t.x, t.y), (160.0, 70.0));
    assert_eq!(ws.editor.undo_label(), Some("Move"));
    ws.undo();
    let t = data(&ws, "e").transform;
    assert_eq!((t.x, t.y), (150.0, 50.0));
    assert!(!ws.editor.can_undo());

    // Shift locks to the main axis.
    drag(&mut ws, [150.0, 50.0], [180.0, 60.0], true);
    let t = data(&ws, "e").transform;
    assert_eq!((t.x, t.y), (180.0, 50.0));
    assert_projections_fresh(&ws.editor);
}

#[test]
fn moving_in_a_scaled_rotated_parent_follows_the_pointer() {
    let mut ws = workspace(TWO_SHAPES);
    let g = key(&ws, "g");
    let mut group = data(&ws, "g");
    group.transform.rotation = 90.0;
    group.transform.scale_x = 2.0;
    ws.editor.apply("Set", |tx| tx.set_node(g, group)).unwrap();
    ws.take_changes();
    // r's center is at g's position (50, 0); select it with ctrl.
    click(&mut ws, [50.0, 1.0], true);
    let r = key(&ws, "r");
    assert_eq!(ws.editor.selection().nodes, [r]);
    let before = ws.node_canvas_bounds(r).unwrap();
    drag(&mut ws, [50.0, 1.0], [60.0, 21.0], false);
    let after = ws.node_canvas_bounds(r).unwrap();
    assert!(
        close(after.min[0] - before.min[0], 10.0),
        "{before:?} {after:?}"
    );
    assert!(
        close(after.min[1] - before.min[1], 20.0),
        "{before:?} {after:?}"
    );
}

#[test]
fn resizing_keeps_the_opposite_handle() {
    let mut ws = workspace(TWO_SHAPES);
    click(&mut ws, [150.0, 50.0], false);
    // Bottom-right corner handle of the ellipse at (165, 65).
    drag(&mut ws, [165.0, 65.0], [175.0, 75.0], false);
    let d = data(&ws, "e");
    assert_eq!(d.geometry, Geometry::Ellipse { w: 40.0, h: 40.0 });
    assert_eq!((d.transform.x, d.transform.y), (155.0, 55.0));
    assert_eq!(ws.editor.undo_label(), Some("Resize"));

    // A group scales; its left edge stays put.
    ws.undo();
    click(&mut ws, [50.0, 5.0], false);
    drag(&mut ws, [70.0, 0.0], [90.0, 0.0], false);
    let t = data(&ws, "g").transform;
    assert!(close(t.scale_x, 1.5) && close(t.x, 60.0), "{t:?}");
    let r = key(&ws, "r");
    let b = ws.node_canvas_bounds(r).unwrap();
    assert!(close(b.min[0], 30.0) && close(b.max[0], 90.0), "{b:?}");
    assert_projections_fresh(&ws.editor);
}

#[test]
fn rotating_around_the_box_center() {
    let mut ws = workspace(TWO_SHAPES);
    click(&mut ws, [150.0, 50.0], false);
    // Just outside the top-right corner (165, 35): the rotation zone.
    let mut drag_rotate = |to: [f32; 2], shift: bool| {
        drag(&mut ws, [170.0, 30.0], to, shift);
    };
    drag_rotate([170.0, 70.0], false);
    let t = data(&ws, "e").transform;
    assert!(
        close(t.rotation, 90.0) && close(t.x, 150.0) && close(t.y, 50.0),
        "{t:?}"
    );
    assert_eq!(ws.editor.undo_label(), Some("Rotate"));
}

#[test]
fn marquee_selects_what_it_touches() {
    let mut ws = workspace(TWO_SHAPES);
    let (g, e) = (key(&ws, "g"), key(&ws, "e"));
    drag(&mut ws, [190.0, 95.0], [140.0, 40.0], false);
    assert_eq!(ws.editor.selection().nodes, [e]);
    drag(&mut ws, [100.0, 90.0], [40.0, 5.0], true);
    assert_eq!(ws.editor.selection().nodes, [e, g]);
    assert!(!ws.editor.can_undo(), "selecting is not an edit");
}

#[test]
fn hidden_locked_and_clipped_parts_are_not_hit() {
    let mut ws = workspace(TWO_SHAPES);
    let e = key(&ws, "e");
    let mut d = data(&ws, "e");
    d.locked = true;
    ws.editor
        .apply("Lock", |tx| tx.set_node(e, d.clone()))
        .unwrap();
    assert_eq!(ws.hit_leaf([150.0, 50.0]), None);
    d.locked = false;
    d.hidden = true;
    ws.editor.apply("Hide", |tx| tx.set_node(e, d)).unwrap();
    assert_eq!(ws.hit_leaf([150.0, 50.0]), None);

    let json = std::fs::read_to_string(format!("{FIXTURES}/clip-basic.json")).unwrap();
    let ws = workspace(&json);
    // Inside the red rect, but outside the ellipse that clips it.
    assert_eq!(ws.hit_leaf([180.0, 35.0]), None);
    assert_eq!(ws.hit_leaf([100.0, 35.0]), Some(key(&ws, "top")));
    // The clip shape itself is not selectable; the cross stroke (on top of
    // the rect) is, where the clip shows it, and not where it is clipped.
    assert_eq!(ws.hit_leaf([70.0, 40.0]), Some(key(&ws, "cross")));
    assert_eq!(ws.hit_leaf([40.0, 20.0]), None);
}

#[test]
fn keyboard_commands() {
    let mut ws = workspace(TWO_SHAPES);
    click(&mut ws, [150.0, 50.0], false);
    ws.nudge([1.0, -10.0]);
    let t = data(&ws, "e").transform;
    assert_eq!((t.x, t.y), (151.0, 40.0));
    ws.delete_selection();
    assert_eq!(
        ws.editor
            .doc()
            .preorder(ws.editor.doc().artboards().next().unwrap().0)
            .len(),
        2
    );
    ws.undo();
    ws.undo();
    assert_eq!(data(&ws, "e").transform.x, 150.0);
    ws.select_all();
    assert_eq!(ws.editor.selection().nodes, [key(&ws, "g"), key(&ws, "e")]);
}

#[test]
fn overlay_shows_frames_selection_and_handles() {
    let mut ws = workspace(TWO_SHAPES);
    assert_eq!(ws.overlay().len(), 1, "the artboard frame");
    click(&mut ws, [150.0, 50.0], false);
    // Frame, outline, box, 8 handles.
    assert_eq!(ws.overlay().len(), 11);
    ws.pointer_move(Pointer::at(50.0, 5.0));
    assert_eq!(ws.hover(), Some(key(&ws, "g")));
    assert_eq!(ws.overlay().len(), 12, "plus the hover outline");
    let (changes, _) = ws.take_changes();
    assert!(changes.selection);
}

#[test]
fn camera_zooms_around_a_point() {
    let mut camera = Camera::default();
    let before = camera.to_canvas([100.0, 50.0]);
    camera.zoom_at(2.5, [100.0, 50.0]);
    assert_eq!(camera.to_canvas([100.0, 50.0]), before);
    let mut ws = workspace(TWO_SHAPES);
    ws.zoom_to_fit();
    // The 200 x 100 artboard fits 400 x 300 minus margins: 304 / 200.
    assert!(close(ws.camera.zoom, 1.52), "{:?}", ws.camera);
    assert!(ws.editor.doc().meta.view.is_some(), "saved with the file");
}

#[test]
fn resize_cursors_follow_rotation() {
    let mut ws = workspace(TWO_SHAPES);
    click(&mut ws, [150.0, 50.0], false);
    // Top-left handle of the 30 x 30 ellipse at (150, 50): a "\" diagonal.
    assert_eq!(ws.cursor([135.0, 35.0]), CursorHint::Resize(135));
    assert_eq!(ws.cursor([150.0, 35.0]), CursorHint::Resize(90));
    let e = key(&ws, "e");
    let mut rotated = data(&ws, "e");
    rotated.transform.rotation = 45.0;
    ws.editor
        .apply("Rotate", |tx| tx.set_node(e, rotated))
        .unwrap();
    // Turned 45° clockwise, the top-left handle sits straight above the
    // center and resizes vertically.
    let h = 15.0 * std::f32::consts::SQRT_2;
    assert_eq!(ws.cursor([150.0, 50.0 - h]), CursorHint::Resize(90));
}
