//! Golden evaluation tests.
//!
//! Every `fixtures/*.json` is loaded, and each animation is sampled at 0, ¼,
//! ½, ¾ and 1 of its duration. The resolved state (world transforms, world
//! opacity, paints) is dumped as text and compared with `fixtures/<name>.golden`.
//! Every `fixtures/invalid/*.json` must fail to load; its golden file holds the
//! error message.
//!
//! To accept changes, run `UPDATE_GOLDEN=1 cargo test -p animate-core --test golden`
//! and review the diff.

use std::{fmt::Write, fs, panic::AssertUnwindSafe, path::Path, rc::Rc};

use animate_core::{Color, Instance, NodeId, PaintKind, load_json};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

#[test]
fn valid_fixtures() {
    check_dir(Path::new(FIXTURES), |json| match load_json(json) {
        Ok(doc) => {
            let mut out = String::new();
            for artboard in &doc.artboards {
                dump_artboard(&mut out, Instance::new(Rc::clone(artboard)));
            }
            out
        }
        Err(err) => panic!("failed to load: {err}"),
    });
}

#[test]
fn invalid_fixtures() {
    check_dir(
        &Path::new(FIXTURES).join("invalid"),
        |json| match load_json(json) {
            Ok(_) => panic!("loaded, but should have been rejected"),
            Err(err) => format!("{err}\n"),
        },
    );
}

fn check_dir(dir: &Path, render: impl Fn(&str) -> String) {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let mut paths: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no fixtures in {}", dir.display());

    let mut failures = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let json = fs::read_to_string(&path).unwrap();
        let actual = std::panic::catch_unwind(AssertUnwindSafe(|| render(&json)))
            .unwrap_or_else(|_| panic!("{name}: see the panic above"));
        let golden = path.with_extension("golden");
        if update {
            fs::write(&golden, &actual).unwrap();
            continue;
        }
        match fs::read_to_string(&golden) {
            Ok(expected) if expected.replace("\r\n", "\n") == actual => {}
            Ok(expected) => failures.push(format!(
                "{name}: output differs from {}\n{}",
                golden.display(),
                first_difference(&expected.replace("\r\n", "\n"), &actual)
            )),
            Err(_) => failures.push(format!("{name}: missing {}", golden.display())),
        }
    }
    assert!(
        failures.is_empty(),
        "{}\n\nRun with UPDATE_GOLDEN=1 to accept the new output.",
        failures.join("\n\n")
    );
}

fn first_difference(expected: &str, actual: &str) -> String {
    let (mut e, mut a) = (expected.lines(), actual.lines());
    for line in 1.. {
        match (e.next(), a.next()) {
            (None, None) => break,
            (x, y) if x == y => {}
            (x, y) => {
                return format!(
                    "line {line}:\n  expected: {}\n  actual:   {}",
                    x.unwrap_or("<end>"),
                    y.unwrap_or("<end>")
                );
            }
        }
    }
    String::new()
}

fn dump_artboard(out: &mut String, mut instance: Instance) {
    let artboard = Rc::clone(instance.artboard());
    writeln!(
        out,
        "artboard {} \"{}\" {}x{} background={}",
        artboard.id,
        artboard.name,
        num(artboard.width),
        num(artboard.height),
        artboard.background.map_or("none".into(), color)
    )
    .unwrap();

    if artboard.animations.is_empty() {
        writeln!(out, "static").unwrap();
        dump_state(out, &instance);
    }
    for (index, animation) in artboard.animations.iter().enumerate() {
        writeln!(
            out,
            "animation {} \"{}\" duration={} loop={:?}",
            animation.id,
            animation.name,
            num(animation.duration),
            animation.loop_mode
        )
        .unwrap();
        instance.set_animation(index);
        for quarter in 0..=4 {
            let t = animation.duration * quarter as f32 / 4.0;
            instance.seek(t);
            writeln!(out, "  t={}", num(t)).unwrap();
            dump_state(out, &instance);
        }
    }
    out.push('\n');
}

fn dump_state(out: &mut String, instance: &Instance) {
    let artboard = instance.artboard();
    for i in 0..artboard.nodes.len() {
        let node = NodeId(i as u32);
        let m = instance.world_transform(node);
        writeln!(
            out,
            "    {} world=[{} {} {} {} {} {}] opacity={}{}",
            artboard.nodes.ids[i],
            num(m.a),
            num(m.b),
            num(m.c),
            num(m.d),
            num(m.e),
            num(m.f),
            num(instance.world_opacity(node)),
            if artboard.nodes.clip[i] { " clip" } else { "" }
        )
        .unwrap();
        let range = artboard.nodes.paints[i];
        for (label, indices) in [("fill", range.fills()), ("stroke", range.strokes())] {
            for p in indices {
                let paint = &instance.paints()[p];
                write!(out, "      {label} ").unwrap();
                if let Some(s) = paint.stroke {
                    write!(
                        out,
                        "width={} cap={:?} join={:?} miter={} ",
                        num(s.width),
                        s.cap,
                        s.join,
                        num(s.miter_limit)
                    )
                    .unwrap();
                }
                let stops = match paint.kind {
                    PaintKind::Solid(c) => {
                        writeln!(out, "solid {}", color(c)).unwrap();
                        continue;
                    }
                    PaintKind::Linear { start, end, stops } => {
                        write!(out, "linear {} -> {}", point(start), point(end)).unwrap();
                        stops
                    }
                    PaintKind::Radial {
                        center,
                        radius,
                        stops,
                    } => {
                        write!(out, "radial {} r={}", point(center), num(radius)).unwrap();
                        stops
                    }
                };
                for stop in &instance.stops()[stops.range()] {
                    write!(out, " | {} {}", num(stop.offset), color(stop.color)).unwrap();
                }
                out.push('\n');
            }
        }
    }
}

/// Four decimals, without negative zero.
fn num(v: f32) -> String {
    let s = format!("{v:.4}");
    if s == "-0.0000" { "0.0000".into() } else { s }
}

fn point(p: [f32; 2]) -> String {
    format!("({}, {})", num(p[0]), num(p[1]))
}

fn color(c: Color) -> String {
    format!("rgba({} {} {} {})", num(c.r), num(c.g), num(c.b), num(c.a))
}
