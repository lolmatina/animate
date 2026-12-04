//! A compact text form of an import, for golden tests: the report, then one
//! line per node and per paint, with contours as path strings (3 decimals).

use std::fmt::Write;

use super::SvgImport;
use crate::{clipboard::ClipNode, model::*};

fn num(v: f32) -> String {
    let r = (f64::from(v) * 1000.0).round() / 1000.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

fn point(p: [f32; 2]) -> String {
    format!("{} {}", num(p[0]), num(p[1]))
}

pub fn dump(import: &SvgImport) -> String {
    let info = &import.info;
    let mut out = format!(
        "{} {} x {}, {} layers\n",
        info.name,
        num(info.width),
        num(info.height),
        info.layers
    );
    for item in &info.items {
        let effect = serde_json::to_string(&item.effect).expect("serializes");
        let kind = serde_json::to_string(&item.kind).expect("serializes");
        writeln!(
            out,
            "{} {} x{}: {} {:?}",
            effect.trim_matches('"'),
            kind.trim_matches('"'),
            item.count,
            item.message,
            item.ids
        )
        .unwrap();
    }
    out.push('\n');
    node(&mut out, &import.root, 0);
    out
}

fn node(out: &mut String, n: &ClipNode, depth: usize) {
    let pad = "  ".repeat(depth);
    let d = &n.data;
    let kind = match &d.geometry {
        Geometry::Group => "group",
        Geometry::Rect { .. } => "rect",
        Geometry::Ellipse { .. } => "ellipse",
        Geometry::Path { .. } => "path",
    };
    let mut line = format!("{pad}{kind}");
    if !d.id.is_empty() {
        write!(line, " #{}", d.id).unwrap();
    }
    if let Some(name) = &d.name {
        write!(line, " {name:?}").unwrap();
    }
    let t = &d.transform;
    let parts = [
        ("x", t.x, 0.0),
        ("y", t.y, 0.0),
        ("rotation", t.rotation, 0.0),
        ("scaleX", t.scale_x, 1.0),
        ("scaleY", t.scale_y, 1.0),
        ("originX", t.origin_x, 0.0),
        ("originY", t.origin_y, 0.0),
    ];
    for (name, v, default) in parts {
        if num(v) != num(default) {
            write!(line, " {name}={}", num(v)).unwrap();
        }
    }
    if d.opacity != 1.0 {
        write!(line, " opacity={}", num(d.opacity)).unwrap();
    }
    if let Geometry::Path { fill_rule, .. } = &d.geometry {
        if *fill_rule == FillRule::Evenodd {
            line.push_str(" evenodd");
        }
    }
    if d.clip {
        line.push_str(" clip");
    }
    if d.hidden {
        line.push_str(" hidden");
    }
    writeln!(out, "{line}").unwrap();
    for p in &d.fills {
        writeln!(out, "{pad}  fill {}", paint(p)).unwrap();
    }
    for p in &d.strokes {
        writeln!(out, "{pad}  stroke {}", paint(p)).unwrap();
    }
    if let Geometry::Path { contours, .. } = &d.geometry {
        for c in contours {
            writeln!(out, "{pad}  {}", contour(c)).unwrap();
        }
    }
    for child in &n.children {
        node(out, child, depth + 1);
    }
}

fn paint(p: &Paint) -> String {
    let stops = |stops: &[Stop]| {
        stops
            .iter()
            .map(|s| format!("{} {:?}", num(s.offset), s.color))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = match &p.kind {
        PaintKind::Solid(c) => format!("{c:?}"),
        PaintKind::Linear {
            start,
            end,
            stops: s,
        } => format!(
            "linear ({}) -> ({}) [{}]",
            point(*start),
            point(*end),
            stops(s)
        ),
        PaintKind::Radial {
            center,
            radius,
            stops: s,
        } => format!(
            "radial ({}) r={} [{}]",
            point(*center),
            num(*radius),
            stops(s)
        ),
    };
    if let Some(s) = &p.stroke {
        write!(
            out,
            " width={} {:?} {:?} miter={}",
            num(s.width),
            s.cap,
            s.join,
            num(s.miter_limit)
        )
        .unwrap();
    }
    out
}

fn contour(c: &Contour) -> String {
    let v = &c.vertices;
    let mut out = format!("M {}", point([v[0].x, v[0].y]));
    let segment = |out: &mut String, a: &Vertex, b: &Vertex| {
        if a.out_handle.is_none() && b.in_handle.is_none() {
            write!(out, " L {}", point([b.x, b.y])).unwrap();
        } else {
            let h1 = a.out_handle.unwrap_or([0.0, 0.0]);
            let h2 = b.in_handle.unwrap_or([0.0, 0.0]);
            write!(
                out,
                " C {} {} {}",
                point([a.x + h1[0], a.y + h1[1]]),
                point([b.x + h2[0], b.y + h2[1]]),
                point([b.x, b.y])
            )
            .unwrap();
        }
    };
    for w in v.windows(2) {
        segment(&mut out, &w[0], &w[1]);
    }
    if c.closed {
        if v.len() > 1 && (v[v.len() - 1].out_handle.is_some() || v[0].in_handle.is_some()) {
            segment(&mut out, &v[v.len() - 1], &v[0]);
        }
        out.push_str(" Z");
    }
    out
}
