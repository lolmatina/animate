//! Randomized edits (`docs/design/phase-2-editor.md` §2.3): long sequences
//! of commands, gestures, undo and redo. After every step the projections
//! must equal fresh builds, and refused edits must leave the document as it
//! was. At the end, undoing everything gives back the opened file and
//! redoing everything gives back the final one.

mod common;

use animate_core::{StrokeCap, StrokeJoin, StrokeStyle};
use animate_editor::*;
use common::{TWO_SHAPES, assert_projections_fresh};
use proptest::prelude::*;

/// One step: what to do, two picks (indices into whatever the step chooses
/// from) and a number in `0..1`.
type Step = (u8, u32, u32, f32);

/// Kinds of steps.
const KINDS: u8 = 20;

/// SVG fixtures for the import step, parsed once.
fn imports() -> &'static [svg::SvgImport] {
    static IMPORTS: std::sync::OnceLock<Vec<svg::SvgImport>> = std::sync::OnceLock::new();
    IMPORTS.get_or_init(|| {
        [
            (
                "clips.svg",
                &include_bytes!("../../../fixtures/svg/clips.svg")[..],
            ),
            (
                "hidden.svg",
                include_bytes!("../../../fixtures/svg/hidden.svg"),
            ),
            (
                "masks.svg",
                include_bytes!("../../../fixtures/svg/masks.svg"),
            ),
            (
                "transforms.svg",
                include_bytes!("../../../fixtures/svg/transforms.svg"),
            ),
        ]
        .iter()
        .map(|(name, bytes)| svg::parse(bytes, name).unwrap())
        .collect()
    })
}

fn live_nodes(editor: &Editor) -> Vec<NodeKey> {
    let doc = editor.doc();
    doc.artboards().flat_map(|(k, _)| doc.preorder(k)).collect()
}

fn pick<T: Copy>(items: &[T], i: u32) -> Option<T> {
    (!items.is_empty()).then(|| items[i as usize % items.len()])
}

fn new_node(kind: u32, x: f32) -> NodeData {
    let geometry = match kind % 4 {
        0 => Geometry::Group,
        1 => Geometry::Rect {
            w: 10.0 + x * 50.0,
            h: 8.0,
            r: x * 4.0,
        },
        2 => Geometry::Ellipse {
            w: 12.0,
            h: 6.0 + x * 20.0,
        },
        _ => Geometry::Path {
            contours: vec![Contour {
                closed: x > 0.5,
                vertices: vec![
                    Vertex::at(0.0, 0.0),
                    Vertex {
                        out_handle: Some([x * 10.0, 0.0]),
                        mode: HandleMode::Detached,
                        ..Vertex::at(20.0, 5.0)
                    },
                    Vertex::at(5.0, 30.0 * x),
                ],
            }],
            fill_rule: FillRule::Evenodd,
        },
    };
    let mut data = NodeData::new("", geometry);
    data.transform.x = x * 100.0;
    if !data.is_group() {
        data.fills
            .push(Paint::solid(Rgba8([(x * 255.0) as u8, 10, 20, 255])));
        if x > 0.3 {
            data.strokes.push(Paint {
                kind: PaintKind::Radial {
                    center: [0.0, 0.0],
                    radius: 5.0,
                    stops: vec![Stop {
                        offset: 0.0,
                        color: Rgba8::BLACK,
                    }],
                },
                stroke: Some(StrokeStyle {
                    width: 1.0 + x,
                    cap: StrokeCap::Round,
                    join: StrokeJoin::Bevel,
                    miter_limit: 4.0,
                }),
            });
        }
    }
    data
}

/// Changes values only (patched in the projection), or geometry.
fn tweak(mut data: NodeData, which: u32, x: f32) -> NodeData {
    match which % 6 {
        0 => data.transform.x += x * 10.0 - 5.0,
        1 => data.transform.rotation = x * 360.0,
        2 => data.opacity = x,
        3 => {
            data.transform.scale_y = 0.5 + x;
            data.transform.origin_x = x;
        }
        4 => {
            if let Some(paint) = data.fills.first_mut() {
                paint.kind = PaintKind::Solid(Rgba8([1, (x * 255.0) as u8, 3, 200]));
            }
            if let Some(stroke) = data.strokes.first_mut().and_then(|p| p.stroke.as_mut()) {
                stroke.width = x * 3.0;
            }
        }
        _ => match &mut data.geometry {
            Geometry::Rect { w, .. } | Geometry::Ellipse { w, .. } => *w = x * 40.0,
            Geometry::Path { contours, .. } => {
                if let Some(v) = contours.first_mut().and_then(|c| c.vertices.first_mut()) {
                    v.x = x * 10.0;
                    v.in_handle = Some([x, -x]);
                }
            }
            Geometry::Group => data.transform.y = x,
        },
    }
    data
}

/// Changes the template's layout (rebuilt in the projection).
fn restructure(mut data: NodeData, which: u32) -> NodeData {
    match which % 4 {
        0 => data.hidden = !data.hidden,
        1 => data.clip = !data.clip,
        2 => {
            data.fills.pop();
        }
        _ => {
            if !data.is_group() {
                data.fills.push(Paint::solid(Rgba8::BLACK));
            }
        }
    }
    data
}

/// Returns whether the step was an edit that succeeded, or `None` when it had
/// nothing to work on.
fn step(editor: &mut Editor, (kind, a, b, x): Step) -> Option<bool> {
    let nodes = live_nodes(editor);
    let artboards: Vec<ArtboardKey> = editor.doc().artboards().map(|(k, _)| k).collect();
    let animations: Vec<AnimationKey> = artboards
        .iter()
        .flat_map(|&k| editor.doc().artboard(k).unwrap().animations.clone())
        .collect();
    let before = editor.save();
    let result = match kind % KINDS {
        0 => {
            let artboard = pick(&artboards, a)?;
            let groups: Vec<NodeKey> = editor
                .doc()
                .preorder(artboard)
                .into_iter()
                .filter(|&n| editor.doc().node(n).unwrap().data.is_group())
                .collect();
            let parent = pick(&groups, b).filter(|_| b % 3 != 0);
            editor.apply("Add", |tx| {
                let key = tx.add_node(artboard, parent, b as usize, new_node(a, x))?;
                tx.selection.nodes.push(key);
                Ok(())
            })
        }
        1 => {
            let node = pick(&nodes, a)?;
            editor.apply("Delete", |tx| tx.delete_nodes(&[node]))
        }
        2 => {
            let (Some(node), Some(target)) = (pick(&nodes, a), pick(&nodes, b)) else {
                return None;
            };
            let parent = (x > 0.3).then_some(target);
            editor.apply("Move", |tx| tx.move_node(node, parent, (x * 4.0) as usize))
        }
        3 => {
            let node = pick(&nodes, a)?;
            let data = tweak(editor.doc().node(node).unwrap().data.clone(), b, x);
            editor.apply("Tweak", |tx| tx.set_node(node, data))
        }
        4 => {
            let node = pick(&nodes, a)?;
            let data = restructure(editor.doc().node(node).unwrap().data.clone(), b);
            editor.apply("Restructure", |tx| tx.set_node(node, data))
        }
        5 => {
            let animation = pick(&animations, a)?;
            let artboard = editor.doc().animation(animation).unwrap().artboard;
            let own = editor.doc().preorder(artboard);
            let node = pick(&own, b)?;
            let (prop, v) = match b % 4 {
                0 => (PropPath::X, KeyValue::Number(x * 50.0)),
                1 => (PropPath::Opacity, KeyValue::Number(x)),
                2 => (
                    PropPath::Color(PaintRef::Fill(0)),
                    KeyValue::Color(Rgba8([0, 0, (x * 255.0) as u8, 255])),
                ),
                _ => (PropPath::StrokeWidth(0), KeyValue::Number(x * 4.0)),
            };
            let ease = if a % 2 == 0 {
                Ease::Cubic([0.4, -x, 0.2, 1.0 + x])
            } else {
                Ease::Hold
            };
            // May be refused by the loader (no fill 0, no stroke 0).
            editor.apply("Key", |tx| {
                let id = tx.set_key(animation, node, prop, x.min(0.999), v, ease)?;
                tx.selection.keys = vec![id];
                Ok(())
            })
        }
        6 => {
            let keys: Vec<KeyId> = animations
                .iter()
                .flat_map(|&an| editor.doc().animation(an).unwrap().tracks.clone())
                .flat_map(|t| t.keys.into_iter().map(|k| k.id))
                .collect();
            let key = pick(&keys, a)?;
            editor.apply("Delete key", |tx| tx.delete_keys(&[key]))
        }
        7 => {
            if b % 2 == 0 || artboards.len() < 2 {
                editor
                    .apply("Add artboard", |tx| {
                        tx.add_artboard(ArtboardData {
                            id: String::new(),
                            name: "More".into(),
                            width: 100.0 * x,
                            height: 40.0,
                            background: (x > 0.5).then_some(Rgba8::BLACK),
                            position: [x, 0.0],
                            guides: Vec::new(),
                        })
                    })
                    .map(|_| ())
            } else {
                let artboard = pick(&artboards, a).unwrap();
                editor.apply("Delete artboard", |tx| tx.delete_artboard(artboard))
            }
        }
        8 => {
            let artboard = pick(&artboards, a)?;
            if b % 3 == 0 && !animations.is_empty() {
                let animation = pick(&animations, a).unwrap();
                editor.apply("Delete animation", |tx| tx.delete_animation(animation))
            } else {
                editor
                    .apply("Add animation", |tx| {
                        tx.add_animation(
                            artboard,
                            AnimationData {
                                id: String::new(),
                                name: "anim".into(),
                                duration: 1.0,
                                fps: None,
                                loop_mode: LoopMode::Loop,
                            },
                        )
                    })
                    .map(|_| ())
            }
        }
        9 => {
            editor.undo();
            Ok(())
        }
        10 => {
            editor.redo();
            Ok(())
        }
        11 => {
            let node = pick(&nodes, a)?;
            let start = editor.doc().node(node).unwrap().data.clone();
            editor.begin("Drag");
            for i in 0..(b % 4) {
                let data = tweak(start.clone(), a + i, x * (i + 1) as f32 / 4.0);
                // A refused update keeps the previous one.
                let _ = editor.update(|tx| tx.set_node(node, data));
                assert_projections_fresh(editor);
            }
            if b % 5 == 0 {
                editor.cancel();
                assert_eq!(editor.save(), before, "cancel restores the document");
            } else {
                editor.commit();
            }
            Ok(())
        }
        13 => {
            let (Some(first), Some(second)) = (pick(&nodes, a), pick(&nodes, b)) else {
                return None;
            };
            let pair = [first, second];
            match b % 6 {
                0 => editor.apply("Group", |tx| tx.group(&pair).map(drop)),
                1 => editor.apply("Ungroup", |tx| tx.ungroup(&[first]).map(drop)),
                2 => editor.apply("Clip", |tx| tx.toggle_clip(&pair)),
                3 => editor.apply("Clip", |tx| tx.toggle_clip(&[first])),
                4 => editor.apply("Convert", |tx| tx.convert_to_path(&[first])),
                _ => {
                    let modes = [
                        HandleMode::Corner,
                        HandleMode::Mirrored,
                        HandleMode::Asymmetric,
                        HandleMode::Detached,
                    ];
                    let mode = modes[(a % 4) as usize];
                    editor.apply("Mode", |tx| {
                        let contours = tx.contours(first)?;
                        let refs: Vec<VertexRef> = contours
                            .iter()
                            .enumerate()
                            .flat_map(|(c, k)| {
                                (0..k.vertices.len()).map(move |i| VertexRef::new(c, i))
                            })
                            .collect();
                        tx.set_vertex_mode(first, &refs, mode)
                    })
                }
            }
        }
        14 => {
            // Animate mode: an edit keys the animation at the playhead, as
            // one transaction or as a gesture; a structure edit is refused.
            let animation = pick(&animations, a)?;
            let artboard = editor.doc().animation(animation).unwrap().artboard;
            let own = editor.doc().preorder(artboard);
            let node = pick(&own, b)?;
            let time = (x * 60.0).round() / 60.0;
            editor.show_animation(artboard, Some(animation), time);
            editor.set_mode(EditMode::Animate {
                animation: Some(animation),
                time,
            });
            let refused = editor.apply("Group", |tx| tx.group(&[node]).map(drop));
            assert!(refused.is_err(), "structure edits are refused");
            let start = editor.shown_data(node);
            let result = if b % 3 == 0 {
                editor.begin("Drag");
                for i in 0..(a % 4) {
                    let data = tweak(start.clone(), b + i, x * (i + 1) as f32 / 4.0);
                    let _ = editor.update(|tx| tx.set_node(node, data));
                    assert_projections_fresh(editor);
                }
                editor.commit();
                Ok(())
            } else {
                // Values only (geometry is not animatable).
                let data = tweak(start, b % 5, x);
                editor.apply("Key", |tx| tx.set_node(node, data))
            };
            editor.set_mode(EditMode::Design);
            result
        }
        15 => {
            // Key edits as the timeline makes them: eases, moves in time.
            let keys: Vec<KeyId> = animations
                .iter()
                .flat_map(|&an| editor.doc().animation(an).unwrap().tracks.clone())
                .flat_map(|t| t.keys.into_iter().map(|k| k.id))
                .collect();
            let key = pick(&keys, a)?;
            let ease = match b % 4 {
                0 => Ease::Hold,
                1 => Ease::Linear,
                2 => Ease::Cubic([0.42, 0.0, 0.58, 1.0]),
                _ => Ease::Cubic([x, 1.5, 0.2, -0.5]),
            };
            match b % 4 {
                0 | 2 => editor.apply("Ease", |tx| tx.set_ease(&[key], ease)),
                1 => editor.apply("Move keys", |tx| tx.move_keys(&[key], x - 0.5, 0.0, None)),
                // The key panel: a frame, or a value (refused on a color key).
                _ if a % 2 == 0 => {
                    editor.apply("Edit keys", |tx| tx.set_keys_time(&[key], x, Some(60.0)))
                }
                _ => editor.apply("Edit keys", |tx| {
                    tx.set_key_value(&[key], KeyValue::Number(x * 10.0))
                }),
            }
        }
        16 => {
            // Curve editor edits as gestures: handle drags (each update a new
            // ease, overshooting) and key drags in time and value.
            let keys: Vec<(KeyId, bool)> = animations
                .iter()
                .flat_map(|&an| editor.doc().animation(an).unwrap().tracks.clone())
                .flat_map(|t| {
                    let color = t.prop.is_color();
                    t.keys.into_iter().map(move |k| (k.id, color))
                })
                .collect();
            let (key, color) = pick(&keys, a)?;
            if b % 2 == 0 {
                editor.begin("Edit curve");
                for i in 0..(a % 5) {
                    let f = (i + 1) as f32 / 5.0;
                    let ease = Ease::Cubic([x * f, 2.0 * f - 0.5, 1.0 - x * f, 1.5 - 3.0 * f]);
                    let _ = editor.update(|tx| tx.set_ease(&[key], ease));
                    assert_projections_fresh(editor);
                }
                editor.commit();
                Ok(())
            } else {
                let dv = if color { 0.0 } else { (x - 0.5) * 40.0 };
                editor.begin("Move keys");
                let mut result = Ok(());
                for i in 0..(a % 4) + 1 {
                    let f = (i + 1) as f32 / 4.0;
                    let fps = (b % 3 != 0).then_some(60.0);
                    result = editor.update(|tx| tx.move_keys(&[key], (x - 0.5) * f, dv * f, fps));
                    assert_projections_fresh(editor);
                }
                editor.commit();
                result
            }
        }
        17 => {
            // Paste (into any artboard) and Alt-drag duplicates (a gesture
            // that duplicates once, then moves the copies), in either mode.
            let node = pick(&nodes, a)?;
            let artboard = editor.doc().node(node).unwrap().artboard;
            let animation = editor
                .doc()
                .artboard(artboard)
                .unwrap()
                .animations
                .first()
                .copied();
            if let (0, Some(animation)) = (b % 2, animation) {
                let time = (x * 60.0).round() / 60.0;
                editor.show_animation(artboard, Some(animation), time);
                editor.set_mode(EditMode::Animate {
                    animation: Some(animation),
                    time,
                });
            }
            let result = if b % 3 == 0 {
                let clip = Clipboard::copy(editor.doc(), &[node]);
                let target = pick(&artboards, b).unwrap();
                let index =
                    (a as usize) % (editor.doc().artboard(target).unwrap().children.len() + 1);
                editor.apply("Paste", |tx| {
                    tx.paste_nodes(&clip, target, None, index).map(drop)
                })
            } else {
                editor
                    .begin_with("Duplicate", |tx| tx.duplicate_nodes(&[node]))
                    .map(|copies| {
                        assert_projections_fresh(editor);
                        let start = editor.shown_data(copies[0]);
                        for i in 0..(a % 4) {
                            let data = tweak(start.clone(), i % 3, x * (i + 1) as f32 / 4.0);
                            let _ = editor.update(|tx| tx.set_node(copies[0], data));
                            assert_projections_fresh(editor);
                        }
                        if b % 5 == 0 {
                            editor.cancel();
                            assert_eq!(editor.save(), before, "cancel restores the document");
                        } else {
                            editor.commit();
                        }
                    })
            };
            editor.set_mode(EditMode::Design);
            result
        }
        18 => {
            // SVG import into an artboard or a new one, in either mode (a
            // new artboard is refused in Animate mode). Skipped in large
            // documents, so long runs stay fast (every step rebuilds every
            // projection to compare).
            if nodes.len() > 60 {
                return None;
            }
            let import = &imports()[a as usize % imports().len()];
            if let (0, Some(&artboard)) = (b % 2, artboards.first()) {
                let animation = editor
                    .doc()
                    .artboard(artboard)
                    .unwrap()
                    .animations
                    .first()
                    .copied();
                editor.set_mode(EditMode::Animate { animation, time: x });
            }
            let placement = match pick(&artboards, a).filter(|_| b % 3 != 0) {
                Some(artboard) => svg::Placement::Artboard {
                    artboard,
                    center: [x * 200.0, 50.0],
                },
                None => svg::Placement::NewArtboard {
                    position: [x * 900.0, 300.0],
                },
            };
            let result = editor.apply("Import SVG", |tx| {
                tx.import_svg(import, placement).map(drop)
            });
            editor.set_mode(EditMode::Design);
            result
        }
        _ => {
            let artboard = pick(&artboards, a)?;
            let own = editor.doc().artboard(artboard).unwrap().animations.clone();
            let animation = pick(&own, b).filter(|_| b % 4 != 0);
            editor.show_animation(artboard, animation, x);
            Ok(())
        }
    };
    if result.is_err() {
        assert_eq!(editor.save(), before, "a refused edit changed the document");
    }
    assert_projections_fresh(editor);
    Some(result.is_ok())
}

/// The generator is only useful if most steps are edits that succeed: a
/// fixed pseudo-random run must succeed at every kind of step, mostly.
#[test]
fn steps_mostly_succeed() {
    let mut editor = Editor::open(TWO_SHAPES).unwrap();
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut tally = [(0u32, 0u32); KINDS as usize];
    for _ in 0..4000 {
        let kind = (next() % u64::from(KINDS)) as u8;
        let s = (
            kind,
            next() as u32,
            next() as u32,
            (next() % 1000) as f32 / 1000.0,
        );
        if let Some(ok) = step(&mut editor, s) {
            let t = &mut tally[kind as usize];
            t.0 += u32::from(ok);
            t.1 += 1;
        }
    }
    println!("succeeded/ran per step: {tally:?}");
    for (kind, (ok, ran)) in tally.iter().enumerate() {
        assert!(*ran >= 30, "step {kind} ran {ran} times");
        // Keys on random properties and moves under random parents are
        // refused often by design; everything else should mostly work.
        let floor = if [2, 5, 13].contains(&kind) {
            0.15
        } else {
            0.5
        };
        assert!(
            *ok as f32 >= floor * *ran as f32,
            "step {kind}: {ok} of {ran} succeeded ({tally:?})"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn undo_and_redo_everything(
        steps in prop::collection::vec((0u8..KINDS, any::<u32>(), any::<u32>(), 0f32..1.0), 1..60)
    ) {
        let mut editor = Editor::open(TWO_SHAPES).unwrap();
        let opened = editor.save();
        for s in steps {
            step(&mut editor, s);
        }
        let last = editor.save();
        let mut undone = 0;
        while editor.undo() {
            undone += 1;
            assert_projections_fresh(&editor);
        }
        prop_assert_eq!(editor.save(), opened);
        // Redo what was undone (a redo stack left by the steps goes further).
        for _ in 0..undone {
            prop_assert!(editor.redo());
        }
        prop_assert_eq!(editor.save(), last);
        assert_projections_fresh(&editor);
        // The final state is a valid runtime file.
        prop_assert!(editor.export().is_ok());
    }
}
