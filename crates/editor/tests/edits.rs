//! Commands, transactions, gestures, history and projection updates.

mod common;

use animate_editor::*;
use common::{TWO_SHAPES, assert_projections_fresh};

fn open() -> (Editor, ArtboardKey) {
    let mut editor = Editor::open(TWO_SHAPES).unwrap();
    editor.take_changes();
    let artboard = editor.doc().artboards().next().unwrap().0;
    (editor, artboard)
}

fn node(editor: &Editor, id: &str) -> NodeKey {
    let doc = editor.doc();
    doc.artboards()
        .flat_map(|(k, _)| doc.preorder(k))
        .find(|&k| doc.node(k).unwrap().data.id == id)
        .unwrap()
}

fn animation(editor: &Editor, artboard: ArtboardKey) -> AnimationKey {
    editor.doc().artboard(artboard).unwrap().animations[0]
}

fn rect(id: &str) -> NodeData {
    let mut data = NodeData::new(
        id,
        Geometry::Rect {
            w: 10.0,
            h: 10.0,
            r: 0.0,
        },
    );
    data.fills.push(Paint::solid(Rgba8([1, 2, 3, 255])));
    data
}

#[test]
fn add_undo_redo_keeps_keys_and_selection() {
    let (mut editor, artboard) = open();
    let before = editor.save();
    let g = node(&editor, "g");
    let added = editor
        .apply("Add rect", |tx| {
            let key = tx.add_node(artboard, Some(g), 0, rect(""))?;
            tx.selection.nodes = vec![key];
            Ok(key)
        })
        .unwrap();
    assert_eq!(editor.doc().node(added).unwrap().data.id, "n1");
    assert_eq!(editor.selection().nodes, [added]);
    assert_eq!(editor.doc().node(g).unwrap().children[0], added);
    let after = editor.save();
    assert_projections_fresh(&editor);

    assert!(editor.undo());
    assert_eq!(editor.save(), before);
    assert!(editor.selection().nodes.is_empty());
    assert_projections_fresh(&editor);

    assert!(editor.redo());
    assert_eq!(editor.save(), after);
    assert_eq!(editor.selection().nodes, [added]);
    assert_eq!(editor.undo_label(), Some("Add rect"));
    assert_projections_fresh(&editor);
}

#[test]
fn deleting_a_group_removes_its_tracks_and_undo_restores_them() {
    let (mut editor, artboard) = open();
    let before = editor.save();
    let g = node(&editor, "g");
    editor.apply("Delete", |tx| tx.delete_nodes(&[g])).unwrap();
    let doc = editor.doc();
    assert!(
        doc.animation(animation(&editor, artboard))
            .unwrap()
            .tracks
            .is_empty()
    );
    assert_eq!(doc.preorder(artboard).len(), 1);
    assert!(!editor.export().unwrap().contains("\"g\""));
    assert_projections_fresh(&editor);

    editor.undo();
    assert_eq!(editor.save(), before);
    assert_projections_fresh(&editor);
}

#[test]
fn a_gesture_is_one_undo_step_and_cancel_restores() {
    let (mut editor, _) = open();
    let e = node(&editor, "e");
    let start = editor.doc().node(e).unwrap().data.clone();
    let moved = |dx: f32| {
        let mut data = start.clone();
        data.transform.x += dx;
        data
    };

    editor.begin("Move");
    for dx in [1.0, 5.0, 12.0] {
        editor.update(|tx| tx.set_node(e, moved(dx))).unwrap();
        assert_eq!(editor.doc().node(e).unwrap().data.transform.x, 150.0 + dx);
        assert_projections_fresh(&editor);
    }
    assert!(!editor.can_undo());
    editor.commit();
    assert_eq!(editor.undo_label(), Some("Move"));
    editor.undo();
    assert_eq!(editor.doc().node(e).unwrap().data, start);
    assert!(!editor.can_undo());

    editor.begin("Move");
    editor.update(|tx| tx.set_node(e, moved(30.0))).unwrap();
    editor.cancel();
    assert_eq!(editor.doc().node(e).unwrap().data, start);
    assert!(!editor.can_undo());
    assert!(editor.can_redo(), "cancel leaves the redo stack alone");
    assert_projections_fresh(&editor);
}

#[test]
fn a_failed_gesture_update_keeps_the_previous_one() {
    let (mut editor, _) = open();
    let e = node(&editor, "e");
    let mut data = editor.doc().node(e).unwrap().data.clone();
    editor.begin("Fade");
    data.opacity = 0.5;
    editor.update(|tx| tx.set_node(e, data.clone())).unwrap();
    data.opacity = 2.0;
    let err = editor
        .update(|tx| tx.set_node(e, data.clone()))
        .unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)), "{err}");
    assert_eq!(editor.doc().node(e).unwrap().data.opacity, 0.5);
    editor.commit();
    assert_projections_fresh(&editor);
}

#[test]
fn edits_the_runtime_would_reject_are_rolled_back() {
    let (mut editor, _) = open();
    let before = editor.save();
    let r = node(&editor, "r");
    // Removing the fill a track animates makes the file invalid.
    let mut data = editor.doc().node(r).unwrap().data.clone();
    data.fills.clear();
    let err = editor
        .apply("Remove fill", |tx| tx.set_node(r, data))
        .unwrap_err();
    assert!(matches!(err, EditError::Load(_)), "{err}");
    assert!(err.to_string().contains("fills.0"), "{err}");
    assert_eq!(editor.save(), before);
    assert!(!editor.can_undo());
    assert_projections_fresh(&editor);

    // A command error after some ops undoes those ops too.
    let e = node(&editor, "e");
    let err = editor
        .apply("Two", |tx| {
            tx.delete_nodes(&[e])?;
            tx.delete_nodes(&[e])
        })
        .unwrap_err();
    assert_eq!(err, EditError::Invalid("no such node".into()));
    assert_eq!(editor.save(), before);
}

#[test]
fn value_and_geometry_edits_patch_structure_edits_rebuild() {
    let (mut editor, artboard) = open();
    let anim = animation(&editor, artboard);
    editor.show_animation(artboard, Some(anim), 0.5);
    let revision = editor.projection(artboard).unwrap().revision();
    let r = node(&editor, "r");
    let r_id = editor.projection(artboard).unwrap().node_id(r).unwrap();

    let mut data = editor.doc().node(r).unwrap().data.clone();
    data.transform.y = 7.0;
    data.transform.rotation = 30.0;
    data.opacity = 0.25;
    if let PaintKind::Linear { stops, .. } = &mut data.strokes[0].kind {
        stops[1].color = Rgba8([9, 9, 9, 128]);
        stops[1].offset = 0.75;
    }
    data.strokes[0].stroke.as_mut().unwrap().width = 6.0;
    editor
        .apply("Style", |tx| tx.set_node(r, data.clone()))
        .unwrap();
    assert_eq!(editor.projection(artboard).unwrap().revision(), revision);
    assert_projections_fresh(&editor);

    data.geometry = Geometry::Rect {
        w: 80.0,
        h: 5.0,
        r: 2.0,
    };
    editor
        .apply("Resize", |tx| tx.set_node(r, data.clone()))
        .unwrap();
    let p = editor.projection_mut(artboard).unwrap();
    assert_eq!(p.revision(), revision);
    assert_eq!(p.take_geometry_changes(), [r_id]);
    assert_projections_fresh(&editor);

    data.fills.push(Paint::solid(Rgba8::BLACK));
    editor
        .apply("Add fill", |tx| tx.set_node(r, data.clone()))
        .unwrap();
    assert_eq!(
        editor.projection(artboard).unwrap().revision(),
        revision + 1
    );
    assert_projections_fresh(&editor);
    // The animation and time survive the rebuild.
    let p = editor.projection(artboard).unwrap();
    assert_eq!((p.animation(), p.time()), (Some(anim), 0.5));
}

#[test]
fn hidden_nodes_are_not_projected_or_exported() {
    let (mut editor, artboard) = open();
    let g = node(&editor, "g");
    let mut data = editor.doc().node(g).unwrap().data.clone();
    data.hidden = true;
    editor.apply("Hide", |tx| tx.set_node(g, data)).unwrap();
    let template = editor.projection(artboard).unwrap().template().clone();
    assert_eq!(template.nodes.ids, ["e"]);
    let exported = editor.export().unwrap();
    assert!(!exported.contains("\"r\""), "{exported}");
    // Both tracks animate the hidden rect.
    assert!(!exported.contains("tracks"), "{exported}");
    // The project file keeps them.
    let saved = editor.save();
    assert!(saved.contains("\"hidden\": true"), "{saved}");
    assert_projections_fresh(&editor);
}

#[test]
fn keys_and_tracks() {
    let (mut editor, artboard) = open();
    let anim = animation(&editor, artboard);
    let e = node(&editor, "e");
    let id = editor
        .apply("Key", |tx| {
            tx.set_key(
                anim,
                e,
                PropPath::Opacity,
                0.5,
                KeyValue::Number(0.2),
                Ease::Hold,
            )
        })
        .unwrap();
    // Setting a key at the same time keeps its ID.
    let again = editor
        .apply("Key", |tx| {
            tx.set_key(
                anim,
                e,
                PropPath::Opacity,
                0.5,
                KeyValue::Number(0.4),
                Ease::Linear,
            )
        })
        .unwrap();
    assert_eq!(id, again);
    let track = editor
        .doc()
        .animation(anim)
        .unwrap()
        .tracks
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        (track.node, track.prop, track.keys.len()),
        (e, PropPath::Opacity, 1)
    );
    assert_eq!(track.keys[0].v, KeyValue::Number(0.4));
    assert_projections_fresh(&editor);

    let err = editor
        .apply("Bad", |tx| {
            tx.set_key(
                anim,
                e,
                PropPath::Opacity,
                0.0,
                KeyValue::Color(Rgba8::BLACK),
                Ease::Linear,
            )
        })
        .unwrap_err();
    assert_eq!(err, EditError::Invalid("value must be a number".into()));

    editor.select(Selection {
        keys: vec![id],
        ..Selection::default()
    });
    editor
        .apply("Delete key", |tx| tx.delete_keys(&[id]))
        .unwrap();
    assert_eq!(editor.doc().animation(anim).unwrap().tracks.len(), 2);
    assert!(editor.selection().keys.is_empty());
    editor.undo();
    assert_eq!(editor.selection().keys, [id]);
    assert_projections_fresh(&editor);
}

#[test]
fn moves_and_their_limits() {
    let (mut editor, artboard) = open();
    let g = node(&editor, "g");
    let r = node(&editor, "r");
    let e = node(&editor, "e");
    editor
        .apply("Move", |tx| tx.move_node(e, Some(g), 0))
        .unwrap();
    assert_eq!(editor.doc().node(g).unwrap().children, [e, r]);
    assert_projections_fresh(&editor);
    let err = editor
        .apply("Move", |tx| tx.move_node(g, Some(g), 0))
        .unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)));
    let err = editor
        .apply("Move", |tx| tx.move_node(g, Some(r), 0))
        .unwrap_err();
    assert_eq!(err, EditError::Invalid("the parent is not a group".into()));
    // Moving to where it already is records nothing.
    editor
        .apply("Move", |tx| tx.move_node(e, Some(g), 0))
        .unwrap();
    assert_eq!(editor.undo_label(), Some("Move"));
    editor.undo();
    assert!(!editor.can_undo());
    assert_eq!(editor.doc().artboard(artboard).unwrap().children, [g, e]);
}

#[test]
fn dirty_follows_the_saved_state() {
    let (mut editor, _) = open();
    assert!(!editor.is_dirty());
    let e = node(&editor, "e");
    editor.apply("Delete", |tx| tx.delete_nodes(&[e])).unwrap();
    assert!(editor.is_dirty());
    editor.save();
    assert!(!editor.is_dirty());
    editor.undo();
    assert!(editor.is_dirty());
    editor.redo();
    assert!(!editor.is_dirty());
}

#[test]
fn artboards_and_animations_come_and_go() {
    let (mut editor, artboard) = open();
    let added = editor
        .apply("Add artboard", |tx| {
            tx.add_artboard(ArtboardData {
                id: "ab".into(),
                name: "Second".into(),
                width: 50.0,
                height: 50.0,
                background: None,
                position: [300.0, 0.0],
                guides: Vec::new(),
            })
        })
        .unwrap();
    assert_eq!(editor.doc().artboard(added).unwrap().data.id, "ab1");
    assert!(editor.projection(added).is_some());
    let anim = editor
        .apply("Add animation", |tx| {
            tx.add_animation(
                added,
                AnimationData {
                    id: String::new(),
                    name: "idle".into(),
                    duration: 2.0,
                    fps: Some(30.0),
                    loop_mode: LoopMode::PingPong,
                },
            )
        })
        .unwrap();
    assert_eq!(editor.doc().animation(anim).unwrap().data.id, "a1");
    editor
        .apply("Delete", |tx| tx.delete_artboard(artboard))
        .unwrap();
    assert!(editor.projection(artboard).is_none());
    assert_eq!(editor.doc().artboards().count(), 1);
    editor.undo();
    assert!(editor.projection(artboard).is_some());
    assert_eq!(editor.doc().artboards().count(), 2);
    assert_projections_fresh(&editor);
    let changes = editor.take_changes();
    assert!(changes.artboard_list && changes.history && changes.document);
}
