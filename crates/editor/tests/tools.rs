//! Milestone 5 tools, driven by scripted pointer events and checked against
//! the document and undo: shape tools, snapping, multi-selection resize and
//! rotate, group/ungroup, clips, convert to path, pen, path editing, guides
//! and rulers.

mod common;

use animate_editor::*;
use common::{TWO_SHAPES, assert_projections_fresh};

/// TWO_SHAPES (artboard 200 x 100 at the origin; group `g` at (50, 0) with
/// rect `r` 40 x 20; ellipse `e` 30 x 30 at (150, 50)) at zoom 1, snapping
/// off.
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

fn roots(ws: &Workspace) -> Vec<NodeKey> {
    ws.editor
        .doc()
        .artboards()
        .next()
        .unwrap()
        .1
        .children
        .clone()
}

fn at(x: f32, y: f32) -> Pointer {
    Pointer::at(x, y)
}

fn with(p: Pointer, f: impl FnOnce(&mut Pointer)) -> Pointer {
    let mut p = p;
    f(&mut p);
    p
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
    drag_with(ws, at(from[0], from[1]), at(to[0], to[1]));
}

fn click(ws: &mut Workspace, p: Pointer) {
    ws.pointer_down(p);
    ws.pointer_up(p);
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn close_rect(a: animate_geometry::Rect, b: animate_geometry::Rect) -> bool {
    (0..2).all(|i| close(a.min[i], b.min[i]) && close(a.max[i], b.max[i]))
}

fn project(ws: &Workspace) -> String {
    ws.editor.project_json()
}

fn contours(ws: &Workspace, node: NodeKey) -> Vec<Contour> {
    match data(ws, node).geometry {
        Geometry::Path { contours, .. } => contours,
        other => panic!("not a path: {other:?}"),
    }
}

// ---- Shape tools ----

#[test]
fn rectangle_tool_draws_one_undo_step() {
    let mut ws = workspace(TWO_SHAPES);
    let before = project(&ws);
    ws.set_tool(Tool::Rect);
    drag(&mut ws, [20.0, 20.0], [60.0, 50.0]);
    let new = *roots(&ws).last().unwrap();
    let d = data(&ws, new);
    assert_eq!(
        d.geometry,
        Geometry::Rect {
            w: 40.0,
            h: 30.0,
            r: 0.0
        }
    );
    assert_eq!((d.transform.x, d.transform.y), (40.0, 35.0));
    assert_eq!(d.fills, [Paint::solid(Rgba8([0xD9, 0xD9, 0xD9, 0xFF]))]);
    assert_eq!(ws.editor.selection().nodes, [new]);
    assert_eq!(ws.tool(), Tool::Select, "back to Select");
    assert_eq!(ws.editor.undo_label(), Some("Draw rectangle"));
    let after = project(&ws);
    ws.undo();
    assert_eq!(project(&ws), before);
    ws.redo();
    assert_eq!(project(&ws), after);
    assert_projections_fresh(&ws.editor);
}

#[test]
fn shape_tools_click_shift_alt_and_outside() {
    let mut ws = workspace(TWO_SHAPES);
    // A click: 100 x 100 from the click.
    ws.set_tool(Tool::Ellipse);
    click(&mut ws, at(10.0, 10.0));
    let d = data(&ws, *roots(&ws).last().unwrap());
    assert_eq!(d.geometry, Geometry::Ellipse { w: 100.0, h: 100.0 });
    assert_eq!((d.transform.x, d.transform.y), (60.0, 60.0));
    // Shift: a circle; Alt: from the center.
    ws.set_tool(Tool::Ellipse);
    drag_with(
        &mut ws,
        at(100.0, 50.0),
        with(at(110.0, 70.0), |p| {
            p.shift = true;
            p.alt = true;
        }),
    );
    let d = data(&ws, *roots(&ws).last().unwrap());
    assert_eq!(d.geometry, Geometry::Ellipse { w: 40.0, h: 40.0 });
    assert_eq!((d.transform.x, d.transform.y), (100.0, 50.0));
    // Outside every artboard: nothing, and a message.
    ws.set_tool(Tool::Rect);
    let count = roots(&ws).len();
    drag(&mut ws, [250.0, 150.0], [300.0, 200.0]);
    assert_eq!(roots(&ws).len(), count);
    assert_eq!(ws.take_status().as_deref(), Some("Draw inside an artboard"));
}

#[test]
fn shapes_land_in_the_artboard_under_the_press() {
    let mut ws = workspace(TWO_SHAPES);
    ws.apply_json(
        r#"[{ "type": "addArtboard", "patch": { "x": 300, "y": 0 } }]"#,
        None,
    )
    .unwrap();
    let second = ws.editor.doc().artboards().nth(1).unwrap().0;
    ws.set_tool(Tool::Rect);
    drag(&mut ws, [310.0, 10.0], [330.0, 30.0]);
    let a = ws.editor.doc().artboard(second).unwrap();
    assert_eq!(a.children.len(), 1);
    let d = data(&ws, a.children[0]);
    assert_eq!(
        (d.transform.x, d.transform.y),
        (20.0, 20.0),
        "artboard space"
    );
}

// ---- Snapping ----

#[test]
fn moving_snaps_to_objects_and_whole_units() {
    let mut ws = workspace(TWO_SHAPES);
    ws.snapping = SnapSettings::default();
    let e = key(&ws, "e");
    // e's center 2 px from the artboard's vertical center line (x = 100)
    // after a drag of -48.
    drag(&mut ws, [150.0, 50.0], [102.0, 50.0]);
    assert_eq!(data(&ws, e).transform.x, 100.0);
    // While dragging, the overlay shows the snap line.
    ws.pointer_down(at(100.0, 50.0));
    ws.pointer_move(at(105.0, 52.0));
    ws.pointer_move(at(101.5, 58.3));
    let snap_lines = ws
        .overlay()
        .iter()
        .filter(|i| {
            i.stroke
                .is_some_and(|(c, _)| c == Rgba8([0xF2, 0x48, 0x22, 0xFF]))
        })
        .count();
    assert!(snap_lines >= 1);
    ws.pointer_up(at(101.5, 58.3));
    let t = data(&ws, e).transform;
    assert_eq!(t.x, 100.0, "snapped to the center line");
    assert_eq!(t.y, 58.0, "rounded to whole units");
    // Ctrl turns snapping off for the drag.
    drag_with(
        &mut ws,
        at(100.0, 58.0),
        with(at(108.5, 58.3), |p| p.ctrl = true),
    );
    let t = data(&ws, e).transform;
    assert!(close(t.x, 108.5) && close(t.y, 58.3), "{t:?}");
}

#[test]
fn resizing_snaps_the_dragged_edge() {
    let mut ws = workspace(TWO_SHAPES);
    ws.snapping = SnapSettings::default();
    click(&mut ws, at(150.0, 50.0));
    // The right edge handle (165, 50) dragged to 2 px from the artboard's
    // right edge (200).
    drag(&mut ws, [165.0, 50.0], [198.0, 50.0]);
    let d = data(&ws, key(&ws, "e"));
    assert_eq!(d.geometry, Geometry::Ellipse { w: 65.0, h: 30.0 });
}

#[test]
fn drawing_snaps_to_points() {
    let mut ws = workspace(TWO_SHAPES);
    ws.snapping = SnapSettings::default();
    ws.set_tool(Tool::Rect);
    // From near the ellipse's box corner (135, 35) to near the artboard's
    // bottom-right corner.
    drag(&mut ws, [137.0, 33.0], [198.0, 101.0]);
    let d = data(&ws, *roots(&ws).last().unwrap());
    assert_eq!(
        d.geometry,
        Geometry::Rect {
            w: 65.0,
            h: 65.0,
            r: 0.0
        }
    );
}

// ---- Several nodes ----

#[test]
fn resizing_several_nodes_scales_the_selection_box() {
    let mut ws = workspace(TWO_SHAPES);
    let (g, e, r) = (key(&ws, "g"), key(&ws, "e"), key(&ws, "r"));
    ws.apply_json(
        &format!(
            r#"[{{ "type": "select", "nodes": ["{}", "{}"] }}]"#,
            json::key_string(g),
            json::key_string(e)
        ),
        None,
    )
    .unwrap();
    // The box: x 30..165, y -10..65. Drag the bottom-right corner (165, 65)
    // so the box doubles in width (to 300) and keeps its height.
    drag(&mut ws, [165.0, 65.0], [300.0, 65.0]);
    let eb = ws.node_canvas_bounds(e).unwrap();
    assert!(
        close_rect(eb, animate_geometry::Rect::new(240.0, 35.0, 300.0, 65.0)),
        "{eb:?}"
    );
    let rb = ws.node_canvas_bounds(r).unwrap();
    assert!(
        close_rect(rb, animate_geometry::Rect::new(30.0, -10.0, 110.0, 10.0)),
        "{rb:?}"
    );
    assert_eq!(ws.editor.undo_label(), Some("Resize"));
    ws.undo();
    // Rotate a quarter turn around the box center (97.5, 27.5): from just
    // outside the top-right corner, down to the right.
    let center = [97.5, 27.5];
    let start = [170.0, -15.0];
    let v = [start[0] - center[0], start[1] - center[1]];
    let end = [center[0] - v[1], center[1] + v[0]];
    drag(&mut ws, start, end);
    let t = data(&ws, e).transform;
    assert!(close(t.rotation, 90.0), "{t:?}");
    // e's center (150, 50) turns to (75, 80).
    assert!(close(t.x, 75.0) && close(t.y, 80.0), "{t:?}");
    assert!(close(data(&ws, g).transform.rotation, 90.0));
    assert_projections_fresh(&ws.editor);
}

// ---- Group, ungroup, clips ----

#[test]
fn group_keeps_placement_and_keys() {
    let mut ws = workspace(TWO_SHAPES);
    let before = project(&ws);
    let (r, e) = (key(&ws, "r"), key(&ws, "e"));
    let bounds = (
        ws.node_canvas_bounds(r).unwrap(),
        ws.node_canvas_bounds(e).unwrap(),
    );
    // r (inside g, with an x track) and e (top level): the group goes where
    // e (the top-most) was, at the artboard root.
    let group = ws.editor.apply("Group", |tx| tx.group(&[e, r])).unwrap();
    let doc = ws.editor.doc();
    assert_eq!(doc.node(group).unwrap().children, [r, e], "paint order");
    assert_eq!(*roots(&ws).last().unwrap(), group);
    // Center of the union of 30..70 x -10..10 and 135..165 x 35..65.
    let t = data(&ws, group).transform;
    assert_eq!((t.x, t.y), (97.5, 27.5));
    assert!(close_rect(ws.node_canvas_bounds(r).unwrap(), bounds.0));
    assert!(close_rect(ws.node_canvas_bounds(e).unwrap(), bounds.1));
    // r's x keys moved by its change of space (g at 50 → group at 97.5).
    let animation = doc.artboards().next().unwrap().1.animations[0];
    let track = &doc.animation(animation).unwrap().tracks[0];
    assert_eq!(track.keys[0].v, KeyValue::Number(-47.5));
    assert_eq!(ws.editor.selection().nodes, [group]);
    assert_projections_fresh(&ws.editor);
    ws.undo();
    assert_eq!(project(&ws), before);

    // Ungroup g: r takes g's translation, keys included.
    let g = key(&ws, "g");
    ws.editor.apply("Ungroup", |tx| tx.ungroup(&[g])).unwrap();
    let d = data(&ws, r);
    assert_eq!(d.transform.x, 50.0);
    assert!(close_rect(ws.node_canvas_bounds(r).unwrap(), bounds.0));
    assert_eq!(ws.editor.selection().nodes, [r]);
    assert!(!ws.editor.doc().is_live_node(g));
    ws.undo();
    assert_eq!(project(&ws), before);
}

#[test]
fn ungrouping_a_rotated_group_bakes_its_transform() {
    let mut ws = workspace(TWO_SHAPES);
    let (g, e) = (key(&ws, "g"), key(&ws, "e"));
    // A group of e alone, then turned and faded.
    let group = ws.editor.apply("Group", |tx| tx.group(&[e])).unwrap();
    let mut d = data(&ws, group);
    d.transform.rotation = 30.0;
    d.transform.scale_x = 2.0;
    d.transform.scale_y = 2.0;
    d.opacity = 0.5;
    ws.editor.apply("Set", |tx| tx.set_node(group, d)).unwrap();
    let bounds = ws.node_canvas_bounds(e).unwrap();
    ws.editor
        .apply("Ungroup", |tx| tx.ungroup(&[group]))
        .unwrap();
    let t = data(&ws, e).transform;
    assert!(close(t.rotation, 30.0) && close(t.scale_x, 2.0), "{t:?}");
    assert!(close(data(&ws, e).opacity, 0.5));
    assert!(close_rect(ws.node_canvas_bounds(e).unwrap(), bounds));
    // A group with a non-uniform scale and a rotated child would skew.
    let group = ws.editor.apply("Group", |tx| tx.group(&[e])).unwrap();
    let mut d = data(&ws, group);
    d.transform.scale_x = 3.0;
    ws.editor.apply("Set", |tx| tx.set_node(group, d)).unwrap();
    let err = ws
        .editor
        .apply("Ungroup", |tx| tx.ungroup(&[group]))
        .unwrap_err();
    assert_eq!(err.to_string(), "the result would be skewed");
    // An animated layer can't be grouped across a rotation.
    let r = key(&ws, "r");
    let mut gd = data(&ws, g);
    gd.transform.rotation = 45.0;
    ws.editor.apply("Set", |tx| tx.set_node(g, gd)).unwrap();
    let err = ws
        .editor
        .apply("Group", |tx| tx.group(&[r, e]))
        .unwrap_err();
    assert_eq!(err.to_string(), "an animated layer can't change space");
}

#[test]
fn clips_are_made_toggled_and_released() {
    let mut ws = workspace(TWO_SHAPES);
    let (g, e) = (key(&ws, "g"), key(&ws, "e"));
    // The bottom-most (g) is a group: refused.
    let err = ws
        .editor
        .apply("Clip", |tx| tx.make_clip(&[g, e]))
        .unwrap_err();
    assert_eq!(err.to_string(), "the bottom layer must be a shape to clip");
    // A rect under the ellipse clips it, in a new group.
    ws.set_tool(Tool::Rect);
    drag(&mut ws, [120.0, 30.0], [160.0, 70.0]);
    let rect = *roots(&ws).last().unwrap();
    // Move the rect below e.
    ws.editor
        .apply("Order", |tx| tx.move_node(rect, None, 1))
        .unwrap();
    let group = ws
        .apply_json(
            &format!(
                r#"[{{ "type": "toggleClip", "nodes": ["{}", "{}"] }}]"#,
                json::key_string(e),
                json::key_string(rect)
            ),
            None,
        )
        .map(|_| ws.editor.selection().nodes[0])
        .unwrap();
    let doc = ws.editor.doc();
    assert_eq!(doc.node(group).unwrap().children, [rect, e]);
    assert!(data(&ws, rect).clip);
    // The clipped part of e is not hit: (140, 50) is inside e but outside
    // the rect? No: the rect spans 120..160; (162, 50) is in e only.
    assert_eq!(ws.hit_leaf([162.0, 50.0]), None);
    assert_eq!(ws.hit_leaf([150.0, 50.0]), Some(e));
    // Toggle again on the group: released, the group stays.
    ws.apply_json(
        &format!(
            r#"[{{ "type": "toggleClip", "nodes": ["{}"] }}]"#,
            json::key_string(group)
        ),
        None,
    )
    .unwrap();
    assert!(!data(&ws, rect).clip);
    assert!(ws.editor.doc().is_live_node(group));
    assert_eq!(ws.editor.selection().nodes, [group]);
    // One shape: clips in place.
    ws.editor.apply("Clip", |tx| tx.make_clip(&[rect])).unwrap();
    assert!(data(&ws, rect).clip);
    // A group holding a clip can't be ungrouped.
    let err = ws
        .editor
        .apply("Ungroup", |tx| tx.ungroup(&[group]))
        .unwrap_err();
    assert_eq!(err.to_string(), "release the clip first");
    assert_projections_fresh(&ws.editor);
}

#[test]
fn right_click_selects_for_the_context_menu() {
    let mut ws = workspace(TWO_SHAPES);
    let (g, e) = (key(&ws, "g"), key(&ws, "e"));
    // An unselected node becomes the selection.
    assert!(ws.context_menu(at(150.0, 50.0)));
    assert_eq!(ws.editor.selection().nodes, [e]);
    // A selected node keeps a multi-selection.
    ws.select_all();
    assert!(ws.context_menu(at(150.0, 50.0)));
    assert_eq!(ws.editor.selection().nodes, [g, e]);
    // Empty space clears it.
    assert!(ws.context_menu(at(100.0, 80.0)));
    assert!(ws.editor.selection().nodes.is_empty());
    // A drag in progress is cancelled.
    ws.pointer_down(at(150.0, 50.0));
    ws.pointer_move(at(170.0, 50.0));
    assert!(ws.context_menu(at(170.0, 50.0)));
    assert_eq!(data(&ws, e).transform.x, 150.0);
    assert!(!ws.editor.can_undo());
    // Other tools show no menu.
    ws.set_tool(Tool::Pen);
    assert!(!ws.context_menu(at(150.0, 50.0)));
}

#[test]
fn convert_to_path_keeps_the_shape() {
    let mut ws = workspace(TWO_SHAPES);
    let e = key(&ws, "e");
    let bounds = ws.node_canvas_bounds(e).unwrap();
    ws.apply_json(
        &format!(
            r#"[{{ "type": "convertToPath", "nodes": ["{}"] }}]"#,
            json::key_string(e)
        ),
        None,
    )
    .unwrap();
    let c = contours(&ws, e);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].vertices.len(), 4);
    assert!(c[0].vertices.iter().all(|v| v.mode == HandleMode::Mirrored));
    assert!(close_rect(ws.node_canvas_bounds(e).unwrap(), bounds));
    assert_eq!(ws.editor.undo_label(), Some("Convert to path"));
    assert!(
        ws.apply_json(
            &format!(
                r#"[{{ "type": "convertToPath", "nodes": ["{}"] }}]"#,
                json::key_string(key(&ws, "g"))
            ),
            None
        )
        .is_err()
    );
}

// ---- Pen ----

#[test]
fn pen_clicks_drags_and_closes() {
    let mut ws = workspace(TWO_SHAPES);
    let before = project(&ws);
    ws.set_tool(Tool::Pen);
    click(&mut ws, at(10.0, 10.0));
    let path = *roots(&ws).last().unwrap();
    let d = data(&ws, path);
    assert_eq!((d.transform.x, d.transform.y), (10.0, 10.0));
    assert_eq!(d.strokes.len(), 1);
    // A drag makes a smooth point: out handle along the drag, in mirrored.
    drag(&mut ws, [60.0, 10.0], [70.0, 20.0]);
    click(&mut ws, at(60.0, 60.0));
    let c = contours(&ws, path);
    assert_eq!(c[0].vertices.len(), 3);
    let v = c[0].vertices[1];
    assert_eq!((v.x, v.y), (50.0, 0.0));
    assert_eq!(v.out_handle, Some([10.0, 10.0]));
    assert_eq!(v.in_handle, Some([-10.0, -10.0]));
    assert_eq!(v.mode, HandleMode::Mirrored);
    assert_eq!(ws.cursor([10.0, 10.0]), CursorHint::PenClose);
    // Clicking the first point closes the contour and ends it.
    click(&mut ws, at(11.0, 9.0));
    let c = contours(&ws, path);
    assert!(c[0].closed);
    assert_eq!(c[0].vertices.len(), 3);
    assert_eq!(ws.editor.undo_label(), Some("Close path"));
    // Every point is one undo step.
    ws.undo();
    assert!(!contours(&ws, path)[0].closed);
    ws.undo();
    assert_eq!(contours(&ws, path)[0].vertices.len(), 2);
    // The pen continues the contour after an undo.
    click(&mut ws, at(10.0, 60.0));
    assert_eq!(contours(&ws, path)[0].vertices.len(), 3);
    for _ in 0..3 {
        ws.undo();
    }
    assert_eq!(project(&ws), before);
    assert_projections_fresh(&ws.editor);
}

#[test]
fn pen_on_a_selected_path_edits_it() {
    let mut ws = workspace(TWO_SHAPES);
    ws.set_tool(Tool::Pen);
    click(&mut ws, at(10.0, 10.0));
    click(&mut ws, at(50.0, 10.0));
    ws.enter();
    let path = *roots(&ws).last().unwrap();
    // Empty space: a new contour in the same path.
    click(&mut ws, at(10.0, 50.0));
    click(&mut ws, at(50.0, 50.0));
    ws.escape();
    assert_eq!(contours(&ws, path).len(), 2);
    // A click on a segment adds a point there.
    assert_eq!(ws.cursor([30.0, 10.0]), CursorHint::PenAdd);
    click(&mut ws, at(30.0, 10.0));
    assert_eq!(contours(&ws, path)[0].vertices.len(), 3);
    assert_eq!(contours(&ws, path)[0].vertices[1].x, 20.0);
    // A click on an inner point removes it.
    assert_eq!(ws.cursor([30.0, 10.0]), CursorHint::PenRemove);
    click(&mut ws, at(30.0, 10.0));
    assert_eq!(contours(&ws, path)[0].vertices.len(), 2);
    // A click on the first endpoint continues from there (reversed).
    click(&mut ws, at(10.0, 10.0));
    click(&mut ws, at(10.0, 30.0));
    let c = contours(&ws, path);
    assert_eq!(c[0].vertices.len(), 3);
    assert_eq!(c[0].vertices[2].pos(), [0.0, 20.0]);
    assert_eq!(c[0].vertices[0].pos(), [40.0, 0.0]);
    // Escape twice: ends the contour, then leaves the pen.
    ws.escape();
    ws.escape();
    assert_eq!(ws.tool(), Tool::Select);
    assert_projections_fresh(&ws.editor);
}

// ---- Path edit mode ----

/// A path with one open contour: (0,0) → (50,0) → (50,50), at (20,20).
fn edit_workspace() -> (Workspace, NodeKey) {
    let mut ws = workspace(TWO_SHAPES);
    ws.set_tool(Tool::Pen);
    for (x, y) in [(20.0, 20.0), (70.0, 20.0), (70.0, 70.0)] {
        click(&mut ws, at(x, y));
    }
    ws.set_tool(Tool::Select);
    let path = *roots(&ws).last().unwrap();
    ws.enter();
    assert_eq!(ws.editing_path(), Some(path));
    (ws, path)
}

#[test]
fn edit_mode_moves_vertices_and_deletes_them() {
    let (mut ws, path) = edit_workspace();
    // Drag the middle vertex.
    drag(&mut ws, [70.0, 20.0], [80.0, 25.0]);
    assert_eq!(contours(&ws, path)[0].vertices[1].pos(), [60.0, 5.0]);
    assert_eq!(ws.editor.undo_label(), Some("Move points"));
    assert_eq!(ws.editor.selection().vertices, [VertexRef::new(0, 1)]);
    // Marquee around the first two, then nudge them.
    drag(&mut ws, [10.0, 10.0], [90.0, 30.0]);
    assert_eq!(
        ws.editor.selection().vertices,
        [VertexRef::new(0, 0), VertexRef::new(0, 1)]
    );
    ws.nudge([0.0, 1.0]);
    assert_eq!(contours(&ws, path)[0].vertices[0].pos(), [0.0, 1.0]);
    // Delete removes the selected vertices, not the path.
    ws.delete_selection();
    assert_eq!(contours(&ws, path)[0].vertices.len(), 1);
    ws.select_all();
    ws.delete_selection();
    assert!(!ws.editor.doc().is_live_node(path), "no vertices left");
    ws.undo();
    assert!(ws.editor.doc().is_live_node(path));
    // Escape leaves path editing; another click selects as usual.
    ws.escape();
    assert_eq!(ws.editing_path(), None);
}

#[test]
fn handles_follow_their_mode() {
    let (mut ws, path) = edit_workspace();
    // Double-click the middle vertex: corner → mirrored, with handles along
    // the neighbors' direction.
    ws.double_click(at(70.0, 20.0));
    let v = contours(&ws, path)[0].vertices[1];
    assert_eq!(v.mode, HandleMode::Mirrored);
    let out = v.out_handle.unwrap();
    // Mirrored: dragging the out handle moves the in handle opposite.
    let h = [70.0 + out[0], 20.0 + out[1]];
    drag(&mut ws, h, [90.0, 20.0]);
    let v = contours(&ws, path)[0].vertices[1];
    assert_eq!(v.out_handle, Some([20.0, 0.0]));
    assert_eq!(v.in_handle, Some([-20.0, 0.0]));
    assert_eq!(ws.editor.undo_label(), Some("Edit handle"));
    // Asymmetric (through JSON): the other handle keeps its length.
    ws.apply_json(
        &format!(
            r#"[{{ "type": "setVertexMode", "node": "{}", "vertices": [[0, 1]], "mode": "asymmetric" }}]"#,
            json::key_string(path)
        ),
        None,
    )
    .unwrap();
    drag(&mut ws, [90.0, 20.0], [70.0, 50.0]);
    let v = contours(&ws, path)[0].vertices[1];
    assert_eq!(v.out_handle, Some([0.0, 30.0]));
    assert!(close(v.in_handle.unwrap()[1], -20.0), "{v:?}");
    // Alt detaches.
    drag_with(
        &mut ws,
        at(70.0, 50.0),
        with(at(80.0, 50.0), |p| p.alt = true),
    );
    let v = contours(&ws, path)[0].vertices[1];
    assert_eq!(v.mode, HandleMode::Detached);
    assert_eq!(v.out_handle, Some([10.0, 30.0]));
    assert!(close(v.in_handle.unwrap()[1], -20.0));
    // Double-click again: corner, no handles.
    ws.double_click(at(70.0, 20.0));
    let v = contours(&ws, path)[0].vertices[1];
    assert_eq!(
        (v.mode, v.in_handle, v.out_handle),
        (HandleMode::Corner, None, None)
    );
    assert_projections_fresh(&ws.editor);
}

#[test]
fn path_selection_query() {
    let (mut ws, path) = edit_workspace();
    click(&mut ws, at(70.0, 70.0));
    let json: serde_json::Value = serde_json::from_str(&ws.path_selection_json()).unwrap();
    assert_eq!(json["node"], json::key_string(path));
    assert_eq!(json["editing"], true);
    assert_eq!(json["vertices"][0]["x"], 50.0);
    assert_eq!(json["vertices"][0]["mode"], "corner");
    ws.apply_json(
        &format!(
            r#"[{{ "type": "setVertex", "node": "{}", "contour": 0, "index": 2, "x": 40, "y": 45 }},
                {{ "type": "setNode", "node": "{0}", "patch": {{ "fillRule": "evenodd" }} }}]"#,
            json::key_string(path)
        ),
        None,
    )
    .unwrap();
    assert_eq!(contours(&ws, path)[0].vertices[2].pos(), [40.0, 45.0]);
    let node: serde_json::Value =
        serde_json::from_str(&ws.node_json(&json::key_string(path))).unwrap();
    assert_eq!(node["fillRule"], "evenodd");
}

// ---- Guides and rulers ----

fn guides(ws: &Workspace) -> Vec<Guide> {
    ws.editor
        .doc()
        .artboards()
        .next()
        .unwrap()
        .1
        .data
        .guides
        .clone()
}

#[test]
fn guides_come_from_the_rulers_and_go_back() {
    let mut ws = workspace(TWO_SHAPES);
    ws.camera = Camera {
        x: -50.0,
        y: -50.0,
        zoom: 1.0,
    };
    ws.set_rulers(true);
    // From the top ruler: a horizontal guide at y = 80 - 50 = 30.
    drag(&mut ws, [100.0, 5.0], [100.0, 80.0]);
    assert_eq!(
        guides(&ws),
        [Guide {
            axis: Axis::Y,
            position: 30.0
        }]
    );
    assert_eq!(ws.editor.undo_label(), Some("Add guide"));
    // From the left ruler: a vertical one.
    drag(&mut ws, [5.0, 100.0], [120.0, 100.0]);
    assert_eq!(guides(&ws)[1].position, 70.0);
    // Hovering a guide shows a resize cursor; dragging moves it.
    assert_eq!(ws.cursor([150.0, 80.0]), CursorHint::Resize(90));
    drag(&mut ws, [150.0, 80.0], [150.0, 90.0]);
    assert_eq!(guides(&ws)[0].position, 40.0);
    // Back onto its ruler: removed.
    drag(&mut ws, [150.0, 90.0], [150.0, 10.0]);
    assert_eq!(guides(&ws).len(), 1);
    assert_eq!(ws.editor.undo_label(), Some("Remove guide"));
    ws.undo();
    assert_eq!(guides(&ws).len(), 2);
    // Outside every artboard (and outside the active one's span): nothing.
    drag(&mut ws, [100.0, 5.0], [100.0, 280.0]);
    assert_eq!(guides(&ws).len(), 2);
}

#[test]
fn objects_snap_to_guides() {
    let mut ws = workspace(TWO_SHAPES);
    ws.snapping = SnapSettings::default();
    ws.apply_json(
        &format!(
            r#"[{{ "type": "setArtboard", "artboard": "{}", "patch": {{ "guides": [{{ "axis": "x", "position": 120 }}] }} }}]"#,
            json::key_string(ws.editor.doc().artboards().next().unwrap().0)
        ),
        None,
    )
    .unwrap();
    let e = key(&ws, "e");
    // e's left edge (135) moves to 2 px from the guide.
    drag(&mut ws, [150.0, 50.0], [133.0, 50.0]);
    assert_eq!(data(&ws, e).transform.x, 135.0, "left edge on the guide");
}

#[test]
fn ruler_display_lists() {
    let mut ws = workspace(TWO_SHAPES);
    assert_eq!(ws.ruler_items(), (Vec::new(), Vec::new()));
    ws.set_rulers(true);
    ws.camera = Camera {
        x: -40.0,
        y: -30.0,
        zoom: 2.0,
    };
    ws.set_viewport(200.0, 120.0);
    // Select g (30..70 x -10..10): shaded on the rulers.
    click(&mut ws, at(2.0 * (50.0 + 40.0), 2.0 * (5.0 + 30.0)));
    assert_eq!(ws.editor.selection().nodes, [key(&ws, "g")]);
    let (top, left) = ws.ruler_items();
    let text = |items: &[RulerItem]| {
        items
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let golden = format!("top\n{}\nleft\n{}\n", text(&top), text(&left));
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/rulers.golden");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(path, &golden).unwrap();
    }
    let expected = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert_eq!(golden, expected, "UPDATE_GOLDEN=1 rewrites {path}");
}
