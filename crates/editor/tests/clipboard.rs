//! Copy, paste, delete and Alt-drag duplicate of layers, in both modes.

mod common;

use animate_editor::*;
use common::{TWO_SHAPES, assert_projections_fresh};

/// TWO_SHAPES (artboard 200 x 100; group `g` at (50, 0) with rect `r`
/// 40 x 20 whose `x` and fill color are keyed; ellipse `e` 30 x 30 at
/// (150, 50)) at zoom 1, snapping off.
fn workspace() -> Workspace {
    let mut ws = Workspace::new(Editor::open(TWO_SHAPES).unwrap());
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

fn artboard(ws: &Workspace) -> ArtboardKey {
    ws.editor.doc().artboards().next().unwrap().0
}

/// Root node IDs of the first artboard, bottom first.
fn roots(ws: &Workspace) -> Vec<String> {
    let doc = ws.editor.doc();
    doc.artboard(artboard(ws))
        .unwrap()
        .children
        .iter()
        .map(|&n| doc.node(n).unwrap().data.id.clone())
        .collect()
}

/// `(node id, prop)` of every track of animation `a`.
fn tracks(ws: &Workspace) -> Vec<(String, PropPath)> {
    let doc = ws.editor.doc();
    let a = doc.artboard(artboard(ws)).unwrap().animations[0];
    doc.animation(a)
        .unwrap()
        .tracks
        .iter()
        .map(|t| (doc.node(t.node).unwrap().data.id.clone(), t.prop))
        .collect()
}

fn x(ws: &Workspace, node: NodeKey) -> f32 {
    ws.editor.doc().node(node).unwrap().data.transform.x
}

fn alt(x: f32, y: f32) -> Pointer {
    Pointer {
        alt: true,
        ..Pointer::at(x, y)
    }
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

#[test]
fn copy_and_paste_bring_subtrees_with_their_tracks() {
    for animate in [false, true] {
        let mut ws = workspace();
        ws.set_animate(animate);
        let g = key(&ws, "g");
        ws.editor.select(Selection::nodes(vec![g]));
        assert_eq!(ws.copy(), Some(("nodes", 1)));
        ws.paste();
        assert_eq!(ws.editor.undo_label(), Some("Paste"));
        // Right above `g`, with fresh IDs; the copy is selected.
        let ids = roots(&ws);
        assert_eq!(ids.len(), 3);
        assert_eq!(ids[0], "g");
        assert_eq!(ids[2], "e");
        let copy = key(&ws, &ids[1]);
        assert_eq!(ws.editor.selection().nodes, [copy]);
        let doc = ws.editor.doc();
        let child = doc.node(copy).unwrap().children[0];
        let child_id = doc.node(child).unwrap().data.id.clone();
        assert_ne!(child_id, "r");
        // The rect's two tracks are copied onto the pasted rect.
        let t = tracks(&ws);
        assert_eq!(t.len(), 4);
        assert!(t.contains(&(child_id.clone(), PropPath::X)));
        assert_projections_fresh(&ws.editor);

        // Pasting again with the copy selected goes above the copy.
        ws.paste();
        assert_eq!(roots(&ws).len(), 4);
        assert_eq!(roots(&ws)[1], ids[1]);
        ws.undo();
        ws.undo();
        assert_eq!(roots(&ws), ["g", "e"]);
        assert_eq!(tracks(&ws).len(), 2);
        assert_projections_fresh(&ws.editor);
    }
}

#[test]
fn pasting_into_another_artboard_leaves_the_tracks() {
    let mut ws = workspace();
    let r = key(&ws, "r");
    ws.editor.select(Selection::nodes(vec![r]));
    ws.copy_nodes();
    let other = ws
        .apply("Add artboard", |tx| {
            tx.add_artboard(ArtboardData {
                id: String::new(),
                name: "Second".into(),
                width: 100.0,
                height: 100.0,
                background: None,
                position: [300.0, 0.0],
                guides: Vec::new(),
            })
        })
        .unwrap();
    ws.editor.select(Selection {
        artboard: Some(other),
        ..Selection::default()
    });
    ws.paste_nodes();
    let doc = ws.editor.doc();
    let pasted = doc.artboard(other).unwrap().children.clone();
    assert_eq!(pasted.len(), 1);
    assert_eq!(
        doc.node(pasted[0]).unwrap().data.id,
        "r",
        "the ID is free there"
    );
    assert_eq!(tracks(&ws).len(), 2, "only the original's tracks");
    assert_projections_fresh(&ws.editor);
}

#[test]
fn delete_works_in_animate_mode_and_undo_brings_the_tracks_back() {
    let mut ws = workspace();
    ws.set_animate(true);
    let g = key(&ws, "g");
    ws.editor.select(Selection::nodes(vec![g]));
    ws.delete_selection();
    assert_eq!(ws.take_status(), None);
    assert_eq!(roots(&ws), ["e"]);
    assert!(tracks(&ws).is_empty());
    ws.undo();
    assert_eq!(roots(&ws), ["g", "e"]);
    assert_eq!(tracks(&ws).len(), 2);
    assert_projections_fresh(&ws.editor);
}

#[test]
fn alt_drag_duplicates_and_moves_the_copy_in_one_step() {
    let mut ws = workspace();
    let e = key(&ws, "e");
    drag_with(&mut ws, alt(150.0, 50.0), alt(170.0, 60.0));
    assert_eq!(ws.editor.undo_label(), Some("Duplicate"));
    let ids = roots(&ws);
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[1], "e", "the copy is right above the original");
    let copy = key(&ws, &ids[2]);
    assert_ne!(copy, e);
    assert_eq!(x(&ws, e), 150.0, "the original stays");
    assert_eq!(x(&ws, copy), 170.0);
    assert_eq!(ws.editor.selection().nodes, [copy]);
    assert_projections_fresh(&ws.editor);

    ws.undo();
    assert_eq!(roots(&ws), ["g", "e"]);
    assert_eq!(ws.editor.selection().nodes, [e]);
    assert!(!ws.editor.can_undo());
    ws.redo();
    assert_eq!(roots(&ws).len(), 3);
    assert_projections_fresh(&ws.editor);
}

#[test]
fn alt_drag_rebuilds_once_then_patches() {
    let mut ws = workspace();
    let ab = artboard(&ws);
    ws.pointer_down(alt(150.0, 50.0));
    ws.pointer_move(alt(160.0, 50.0));
    let revision = ws.editor.projection(ab).unwrap().revision();
    for i in 1..=5 {
        ws.pointer_move(alt(160.0 + 3.0 * i as f32, 52.0));
        assert_projections_fresh(&ws.editor);
    }
    ws.pointer_up(alt(175.0, 52.0));
    assert_eq!(ws.editor.projection(ab).unwrap().revision(), revision);
}

#[test]
fn alt_drag_in_animate_mode_keys_the_copy_only() {
    let mut ws = workspace();
    ws.set_animate(true);
    let e = key(&ws, "e");
    drag_with(&mut ws, alt(150.0, 50.0), alt(170.0, 50.0));
    let ids = roots(&ws);
    let copy = key(&ws, &ids[2]);
    // At time 0 the move keys the copy's x; the original has no track.
    let t = tracks(&ws);
    assert!(t.contains(&(ids[2].clone(), PropPath::X)));
    assert!(!t.iter().any(|(id, _)| id == "e"));
    assert_eq!(x(&ws, e), 150.0);
    assert_ne!(copy, e);
    assert_projections_fresh(&ws.editor);
}

#[test]
fn escape_during_an_alt_drag_leaves_nothing() {
    let mut ws = workspace();
    let e = key(&ws, "e");
    ws.pointer_down(alt(150.0, 50.0));
    ws.pointer_move(alt(160.0, 50.0));
    ws.pointer_move(alt(175.0, 50.0));
    assert_eq!(roots(&ws).len(), 3);
    ws.escape();
    assert_eq!(roots(&ws), ["g", "e"]);
    assert_eq!(x(&ws, e), 150.0);
    assert!(!ws.editor.can_undo());
    assert_projections_fresh(&ws.editor);
}

#[test]
fn paste_pastes_what_was_copied_last() {
    let mut ws = workspace();
    ws.set_animate(true);
    let r = key(&ws, "r");
    let first_key = ws
        .editor
        .doc()
        .track_keys(ws.animation().unwrap(), r, PropPath::X)
        .unwrap()[0]
        .id;
    // Keys selected: Ctrl+C copies keys.
    ws.editor.select(Selection {
        nodes: vec![r],
        keys: vec![first_key],
        ..Selection::default()
    });
    assert_eq!(ws.copy(), Some(("keys", 1)));
    // Then layers.
    ws.editor.select(Selection::nodes(vec![key(&ws, "e")]));
    assert_eq!(ws.copy(), Some(("nodes", 1)));
    ws.paste();
    assert_eq!(ws.editor.undo_label(), Some("Paste"));
    assert_eq!(roots(&ws).len(), 3);
    // Nothing selected: nothing copied, the clipboard stays.
    ws.editor.select(Selection::default());
    assert_eq!(ws.copy(), None);
    assert!(ws.can_paste_nodes());

    // Keys copied last, in Design mode: refused with a hint.
    ws.editor.select(Selection {
        nodes: vec![r],
        keys: vec![first_key],
        ..Selection::default()
    });
    ws.copy();
    ws.set_animate(false);
    ws.take_status();
    ws.paste();
    assert_eq!(
        ws.take_status().as_deref(),
        Some("Switch to Animate mode to paste keys.")
    );
}
