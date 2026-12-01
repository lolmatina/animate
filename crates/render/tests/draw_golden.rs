//! Golden draw-command tests.
//!
//! Every `fixtures/*.json` is drawn through a recording [`Renderer`] at the
//! start, middle and end of each animation. The command stream (path data,
//! transforms, paints, layers, clips) is compared with `fixtures/<name>.draw.golden`.
//!
//! To accept changes, run `UPDATE_GOLDEN=1 cargo test -p animate-render --test draw_golden`
//! and review the diff.

use std::{fmt::Write, fs, rc::Rc};

use animate_core::{Color, GradientStop, Instance, Mat2D, Paint, PaintKind, load_json};
use animate_render::{PathData, PathId, Rect, Renderer, Scene};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

#[derive(Default)]
struct Recorder {
    out: String,
    paths: usize,
}

impl Renderer for Recorder {
    fn create_path(&mut self, path: &PathData) -> PathId {
        let id = self.paths;
        self.paths += 1;
        write!(self.out, "path #{id} {:?}", path.fill_rule).unwrap();
        let mut points = path.points.iter();
        for verb in &path.verbs {
            let n = match verb {
                animate_geometry::Verb::Move => {
                    self.out.push_str(" M");
                    1
                }
                animate_geometry::Verb::Line => {
                    self.out.push_str(" L");
                    1
                }
                animate_geometry::Verb::Cubic => {
                    self.out.push_str(" C");
                    3
                }
                animate_geometry::Verb::Close => {
                    self.out.push_str(" Z");
                    0
                }
            };
            for p in points.by_ref().take(n) {
                write!(self.out, " {},{}", num(p[0]), num(p[1])).unwrap();
            }
        }
        self.out.push('\n');
        PathId(id as u32)
    }

    fn delete_path(&mut self, path: PathId) {
        writeln!(self.out, "delete #{}", path.0).unwrap();
    }

    fn begin_frame(&mut self, width: u32, height: u32) {
        writeln!(self.out, "  begin {width}x{height}").unwrap();
    }

    fn draw_path(
        &mut self,
        path: PathId,
        m: &Mat2D,
        paint: &Paint,
        stops: &[GradientStop],
        opacity: f32,
    ) {
        write!(
            self.out,
            "    draw #{} [{} {} {} {} {} {}] opacity={} ",
            path.0,
            num(m.a),
            num(m.b),
            num(m.c),
            num(m.d),
            num(m.e),
            num(m.f),
            num(opacity)
        )
        .unwrap();
        if let Some(s) = paint.stroke {
            write!(self.out, "stroke width={} ", num(s.width)).unwrap();
        } else {
            self.out.push_str("fill ");
        }
        match paint.kind {
            PaintKind::Solid(c) => write!(self.out, "solid {}", color(c)).unwrap(),
            PaintKind::Linear { .. } => self.out.push_str("linear"),
            PaintKind::Radial { .. } => self.out.push_str("radial"),
        }
        for stop in stops {
            write!(self.out, " | {} {}", num(stop.offset), color(stop.color)).unwrap();
        }
        self.out.push('\n');
    }

    fn push_layer(&mut self, b: Rect, opacity: f32) {
        writeln!(
            self.out,
            "    push_layer [{} {} {} {}] opacity={}",
            num(b.min[0]),
            num(b.min[1]),
            num(b.max[0]),
            num(b.max[1]),
            num(opacity)
        )
        .unwrap();
    }

    fn pop_layer(&mut self) {
        self.out.push_str("    pop_layer\n");
    }

    fn push_clip(&mut self, path: PathId, m: &Mat2D) {
        writeln!(
            self.out,
            "    push_clip #{} [{} {} {} {} {} {}]",
            path.0,
            num(m.a),
            num(m.b),
            num(m.c),
            num(m.d),
            num(m.e),
            num(m.f)
        )
        .unwrap();
    }

    fn pop_clip(&mut self) {
        self.out.push_str("    pop_clip\n");
    }

    fn end_frame(&mut self) {
        self.out.push_str("  end\n");
    }
}

#[test]
fn draw_commands() {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let mut paths: Vec<_> = fs::read_dir(FIXTURES)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty());

    let mut failures = Vec::new();
    for path in paths {
        let actual = record(&fs::read_to_string(&path).unwrap());
        let golden = path.with_extension("draw.golden");
        if update {
            fs::write(&golden, &actual).unwrap();
            continue;
        }
        match fs::read_to_string(&golden) {
            Ok(expected) if expected.replace("\r\n", "\n") == actual => {}
            Ok(expected) => {
                let line = expected
                    .lines()
                    .zip(actual.lines())
                    .position(|(e, a)| e != a)
                    .map_or("length".into(), |i| format!("line {}", i + 1));
                failures.push(format!("{}: differs at {line}", golden.display()));
            }
            Err(_) => failures.push(format!("missing {}", golden.display())),
        }
    }
    assert!(
        failures.is_empty(),
        "{}\n\nRun with UPDATE_GOLDEN=1 to accept the new output.",
        failures.join("\n")
    );
}

fn record(json: &str) -> String {
    let doc = load_json(json).expect("valid fixture");
    let mut recorder = Recorder::default();
    for artboard in &doc.artboards {
        writeln!(recorder.out, "artboard {}", artboard.id).unwrap();
        let mut scene = Scene::new(&mut recorder, Rc::clone(artboard));
        let mut instance = Instance::new(Rc::clone(artboard));
        let (w, h) = (artboard.width as u32, artboard.height as u32);
        let view = Mat2D::IDENTITY;
        if artboard.animations.is_empty() {
            writeln!(recorder.out, "static").unwrap();
            scene.draw(&mut recorder, &instance, &view, w, h);
        }
        for (index, animation) in artboard.animations.iter().enumerate() {
            instance.set_animation(index);
            for half in 0..=2 {
                let t = animation.duration * half as f32 / 2.0;
                instance.seek(t);
                writeln!(recorder.out, "{} t={}", animation.id, num(t)).unwrap();
                scene.draw(&mut recorder, &instance, &view, w, h);
            }
        }
        scene.destroy(&mut recorder);
    }
    recorder.out
}

fn num(v: f32) -> String {
    let s = format!("{v:.3}");
    if s == "-0.000" { "0.000".into() } else { s }
}

fn color(c: Color) -> String {
    format!("rgba({} {} {} {})", num(c.r), num(c.g), num(c.b), num(c.a))
}
