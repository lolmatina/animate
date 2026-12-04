//! Editor core timings on a generated document (local only, not in CI):
//! `cargo run --release -p animate-editor --example bench`.
//!
//! 1,000 nodes (10 groups of 99 shapes, rects, ellipses and paths), one
//! animation with 300 tracks. Measures opening, a value edit (patched), a
//! geometry edit (patched, one path), a structural edit (projection rebuilt),
//! a drag gesture update, undo, save and export.

use std::{fmt::Write, time::Instant};

use animate_editor::*;

fn document() -> String {
    let mut nodes = String::new();
    let mut tracks = String::new();
    for g in 0..10 {
        write!(
            nodes,
            r#"{{ "id": "g{g}", "type": "group", "transform": {{ "x": {} }} }},"#,
            g * 50
        )
        .unwrap();
        for i in 0..99 {
            let id = format!("s{g}_{i}");
            let shape = match i % 3 {
                0 => r#""type": "rect", "w": 20, "h": 10, "r": 2"#.to_owned(),
                1 => r#""type": "ellipse", "w": 12, "h": 12"#.to_owned(),
                _ => r#""type": "path", "contours": [{ "closed": true, "vertices": [{ "x": 0, "y": 0, "out": [5, 0] }, { "x": 10, "y": 3 }, { "x": 2, "y": 9, "in": [0, 4] }] }]"#.to_owned(),
            };
            write!(
                nodes,
                r##"{{ "id": "{id}", "parent": "g{g}", {shape}, "transform": {{ "x": {i}, "y": {g} }},
                   "fills": [{{ "type": "solid", "color": "#336699" }}],
                   "strokes": [{{ "type": "solid", "color": "#000000", "width": 1 }}] }},"##
            )
            .unwrap();
            if i % 33 < 10 {
                write!(
                    tracks,
                    r#"{{ "node": "{id}", "prop": "rotation", "keys": [{{ "t": 0, "v": 0, "ease": [0.4, 0, 0.2, 1] }}, {{ "t": 1, "v": 90 }}] }},"#
                )
                .unwrap();
            }
        }
    }
    nodes.pop();
    tracks.pop();
    format!(
        r#"{{ "version": 1, "artboards": [{{ "id": "ab", "name": "Bench", "width": 800, "height": 600,
            "nodes": [{nodes}],
            "animations": [{{ "id": "a", "name": "spin", "duration": 1, "loop": "loop", "tracks": [{tracks}] }}] }}] }}"#
    )
}

fn time<R>(label: &str, runs: u32, mut f: impl FnMut() -> R) {
    let mut samples: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(f());
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[samples.len() * 95 / 100];
    println!("{label:<28} median {median:7.3} ms   p95 {p95:7.3} ms");
}

fn main() {
    let json = document();
    let mut editor = Editor::open(&json).unwrap();
    let artboard = editor.doc().artboards().next().unwrap().0;
    let animation = editor.doc().artboard(artboard).unwrap().animations[0];
    editor.show_animation(artboard, Some(animation), 0.5);
    let nodes = editor.doc().preorder(artboard);
    let rect = nodes[1];
    let path = nodes[3];
    println!(
        "{} nodes, {} tracks",
        nodes.len(),
        editor.doc().animation(animation).unwrap().tracks.len()
    );

    time("open", 20, || Editor::open(&json).unwrap());

    let base = editor.doc().node(rect).unwrap().data.clone();
    let mut n = 0.0;
    time("value edit (patch)", 200, || {
        n += 1.0;
        let mut data = base.clone();
        data.transform.x = n;
        editor.apply("Move", |tx| tx.set_node(rect, data)).unwrap();
    });

    let path_data = editor.doc().node(path).unwrap().data.clone();
    time("geometry edit (patch)", 200, || {
        n += 1.0;
        let mut data = path_data.clone();
        if let Geometry::Path { contours, .. } = &mut data.geometry {
            contours[0].vertices[0].x = n;
        }
        editor
            .apply("Edit path", |tx| tx.set_node(path, data))
            .unwrap();
    });

    time("structural edit (rebuild)", 50, || {
        let mut data = base.clone();
        data.hidden = !editor.doc().node(rect).unwrap().data.hidden;
        editor.apply("Hide", |tx| tx.set_node(rect, data)).unwrap();
    });

    editor.begin("Drag");
    time("gesture update (patch)", 200, || {
        n += 1.0;
        let mut data = base.clone();
        data.transform.y = n;
        editor.update(|tx| tx.set_node(rect, data)).unwrap();
    });
    editor.commit();

    time("undo + redo (patch)", 100, || {
        editor.undo();
        editor.redo();
    });

    // Animate mode: dragging keys the rotation track of an animated shape
    // (its tracks stay the same, so the projection is patched).
    let animated = nodes[1];
    editor.set_mode(EditMode::Animate {
        animation: Some(animation),
        time: 0.5,
    });
    let start = editor.shown_data(animated);
    let revision = editor.projection(artboard).unwrap().revision();
    editor.begin("Rotate");
    time("animate drag update (keys)", 200, || {
        n += 1.0;
        let mut data = start.clone();
        data.transform.rotation = n;
        editor.update(|tx| tx.set_node(animated, data)).unwrap();
    });
    editor.commit();
    assert_eq!(
        editor.projection(artboard).unwrap().revision(),
        revision,
        "keying an animated property patches"
    );
    editor.begin("Move keys");
    let ids: Vec<KeyId> = editor
        .doc()
        .animation(animation)
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.keys.iter().map(|k| k.id))
        .collect();
    time("drag 600 keys (update)", 100, || {
        n += 1.0;
        let delta = (n % 10.0) / 60.0;
        editor
            .update(|tx| tx.move_keys(&ids, delta, 0.0, Some(60.0)))
            .unwrap();
    });
    editor.commit();
    editor.set_mode(EditMode::Design);
    time("save", 20, || editor.save());
    time("export (with load check)", 20, || editor.export().unwrap());

    // Curve editor (milestone 7): a handle drag update on the workspace
    // (pointer to ease, one `set_ease`, projection patched), and the
    // graph's display list with 20 shown tracks.
    let mut ws = Workspace::new(Editor::open(&json).unwrap());
    ws.set_viewport(1200.0, 800.0);
    ws.set_animate(true);
    ws.set_timeline_size(1000.0, 240.0);
    ws.set_curves_size(1000.0, 300.0);
    let animated: Vec<NodeKey> = {
        let doc = ws.editor.doc();
        let a = ws.animation().unwrap();
        doc.animation(a)
            .unwrap()
            .tracks
            .iter()
            .map(|t| t.node)
            .collect()
    };
    ws.editor.select(Selection::nodes(vec![animated[0]]));
    let key = ws
        .editor
        .doc()
        .animation(ws.animation().unwrap())
        .unwrap()
        .tracks[0]
        .keys[0]
        .id;
    ws.editor.select(Selection {
        keys: vec![key],
        ..ws.editor.selection().clone()
    });
    ws.curves_items();
    // The out handle of `[0.4, 0, 0.2, 1]` on 0 → 90 over 1 s.
    let handle = Pointer::at(ws.timeline_x(0.4), ws.curves_y(0.0));
    let revision = ws.editor.projection(artboard).unwrap().revision();
    ws.curves_pointer_down(handle);
    let mut step = 0.0;
    time("curve handle drag update", 200, || {
        step += 1.0;
        ws.curves_pointer_move(Pointer::at(
            handle.x + 4.0 + step % 50.0,
            handle.y - 10.0 - step % 80.0,
        ));
    });
    ws.curves_pointer_up(Pointer::at(handle.x + 10.0, handle.y - 20.0));
    assert_eq!(
        ws.editor.projection(artboard).unwrap().revision(),
        revision,
        "handle drags patch"
    );
    assert_eq!(ws.editor.undo_label(), Some("Edit curve"));
    ws.editor.select(Selection::nodes(animated[..20].to_vec()));
    assert_eq!(ws.curve_tracks().0.len(), 20);
    time("curves display list (20)", 200, || ws.curves_items().len());

    // SVG import (milestone 8): a generated SVG with 2,000 paths (shapes,
    // curves, gradients, groups with transforms and clips) parsed, mapped,
    // inserted and projected into the 1,000-node document, then undone.
    let svg = generated_svg(2000);
    let parsed = svg::parse(svg.as_bytes(), "bench.svg").unwrap();
    println!(
        "SVG: {} KB, {} layers",
        svg.len() / 1024,
        parsed.info.layers
    );
    time("svg parse + map (2,000)", 20, || {
        svg::parse(svg.as_bytes(), "bench.svg").unwrap()
    });
    let mut ws = Workspace::new(Editor::open(&json).unwrap());
    ws.set_viewport(1200.0, 800.0);
    time("svg import (2,000) + undo", 20, || {
        ws.import_svg(
            svg.as_bytes(),
            "bench.svg",
            svg::SvgTarget::Artboard(None),
            false,
        )
        .unwrap();
        ws.undo();
    });
}

/// An SVG with `n` paths in groups of 10, every group transformed and every
/// fifth one clipped.
fn generated_svg(n: usize) -> String {
    let mut body = String::new();
    for g in 0..n / 10 {
        let (x, y) = ((g % 20) as f32 * 50.0, (g / 20) as f32 * 50.0);
        let clip = if g % 5 == 0 {
            r#" clip-path="url(#c)""#
        } else {
            ""
        };
        body += &format!(
            r#"<g id="g{g}" transform="translate({x} {y}) rotate({})"{clip}>"#,
            g % 45
        );
        for i in 0..10 {
            let fill = if i % 3 == 0 {
                "url(#lg)".to_owned()
            } else {
                format!("#{:02x}80c0", (i * 25) % 256)
            };
            body += &format!(
                r##"<path id="p{g}_{i}" d="M{i} 0 C {a} 10 20 {a} 30 30 Q 15 40 0 30 Z" fill="{fill}" stroke="#123" stroke-width="1.5"/>"##,
                a = i * 2
            );
        }
        body += "</g>";
    }
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="1000">
<defs><linearGradient id="lg"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient>
<clipPath id="c"><circle cx="20" cy="20" r="18"/></clipPath></defs>{body}</svg>"##
    )
}
