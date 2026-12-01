//! Triangle meshes for GPU backends, via `lyon`.

use animate_core::{FillRule, StrokeCap, StrokeJoin, StrokeStyle};
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions,
    StrokeTessellator, StrokeVertex, VertexBuffers,
    math::point,
    path::{Path, path::Builder},
};

use crate::{PathData, Verb};

/// Indexed triangles in the path's local coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// Tessellates the inside of `path` (using its fill rule). `tolerance` is the
/// maximum distance, in local units, between curves and their flattened
/// approximation. Open subpaths are filled as if closed, like Canvas2D.
pub fn fill_mesh(path: &PathData, tolerance: f32) -> Mesh {
    let options = FillOptions::tolerance(tolerance).with_fill_rule(match path.fill_rule {
        FillRule::Nonzero => lyon_tessellation::FillRule::NonZero,
        FillRule::Evenodd => lyon_tessellation::FillRule::EvenOdd,
    });
    let mut buffers: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    let result = FillTessellator::new().tessellate_path(
        &to_lyon(path),
        &options,
        &mut BuffersBuilder::new(&mut buffers, |v: FillVertex| v.position().to_array()),
    );
    finish(buffers, result.is_ok())
}

/// Tessellates the outline of `path` with `style`. Empty for zero width.
pub fn stroke_mesh(path: &PathData, style: &StrokeStyle, tolerance: f32) -> Mesh {
    if style.width <= 0.0 {
        return Mesh::default();
    }
    let options = StrokeOptions::tolerance(tolerance)
        .with_line_width(style.width)
        .with_line_cap(match style.cap {
            StrokeCap::Butt => LineCap::Butt,
            StrokeCap::Round => LineCap::Round,
            StrokeCap::Square => LineCap::Square,
        })
        .with_line_join(match style.join {
            // Like Canvas2D: miter joins past the limit fall back to bevel.
            StrokeJoin::Miter => LineJoin::Miter,
            StrokeJoin::Round => LineJoin::Round,
            StrokeJoin::Bevel => LineJoin::Bevel,
        })
        // lyon requires a limit of at least 1; smaller limits behave the same.
        .with_miter_limit(style.miter_limit.max(StrokeOptions::MINIMUM_MITER_LIMIT));
    let mut buffers: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    let result = StrokeTessellator::new().tessellate_path(
        &to_lyon(path),
        &options,
        &mut BuffersBuilder::new(&mut buffers, |v: StrokeVertex| v.position().to_array()),
    );
    finish(buffers, result.is_ok())
}

/// A failed tessellation (lyon rejects some degenerate input) draws nothing
/// rather than a partial mesh.
fn finish(buffers: VertexBuffers<[f32; 2], u32>, ok: bool) -> Mesh {
    if !ok {
        return Mesh::default();
    }
    Mesh {
        vertices: buffers.vertices,
        indices: buffers.indices,
    }
}

fn to_lyon(path: &PathData) -> Path {
    let mut builder = Path::builder();
    let mut points = path.points.iter().map(|&[x, y]| point(x, y));
    let mut open = false;
    let mut current = point(0.0, 0.0);
    let ensure_open = |builder: &mut Builder, open: &mut bool, at| {
        if !*open {
            builder.begin(at);
            *open = true;
        }
    };
    for verb in &path.verbs {
        match verb {
            Verb::Move => {
                let Some(p) = points.next() else { break };
                if open {
                    builder.end(false);
                }
                builder.begin(p);
                open = true;
                current = p;
            }
            Verb::Line => {
                let Some(p) = points.next() else { break };
                ensure_open(&mut builder, &mut open, current);
                builder.line_to(p);
                current = p;
            }
            Verb::Cubic => {
                let (Some(c1), Some(c2), Some(p)) = (points.next(), points.next(), points.next())
                else {
                    break;
                };
                ensure_open(&mut builder, &mut open, current);
                builder.cubic_bezier_to(c1, c2, p);
                current = p;
            }
            Verb::Close => {
                if open {
                    builder.end(true);
                    open = false;
                }
            }
        }
    }
    if open {
        builder.end(false);
    }
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rect, build_path};
    use animate_core::Shape;

    fn area(mesh: &Mesh) -> f32 {
        mesh.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
                ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum()
    }

    fn style(width: f32) -> StrokeStyle {
        StrokeStyle {
            width,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            miter_limit: 4.0,
        }
    }

    #[test]
    fn fills_cover_the_shape_area() {
        let rect = PathData::rect(Rect::new(0.0, 0.0, 10.0, 4.0));
        assert!((area(&fill_mesh(&rect, 0.1)) - 40.0).abs() < 1e-3);

        let ellipse = build_path(&Shape::Ellipse { w: 20.0, h: 10.0 }).unwrap();
        let expected = std::f32::consts::PI * 10.0 * 5.0;
        assert!((area(&fill_mesh(&ellipse, 0.01)) - expected).abs() < 0.5);
    }

    #[test]
    fn evenodd_leaves_a_hole() {
        let mut path = PathData::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        // Inner square, same winding.
        let inner = PathData::rect(Rect::new(2.0, 2.0, 8.0, 8.0));
        path.verbs.extend(&inner.verbs);
        path.points.extend(&inner.points);
        assert!((area(&fill_mesh(&path, 0.1)) - 100.0).abs() < 1e-3);
        path.fill_rule = FillRule::Evenodd;
        assert!((area(&fill_mesh(&path, 0.1)) - 64.0).abs() < 1e-3);
    }

    #[test]
    fn stroke_area_is_perimeter_times_width() {
        let rect = PathData::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        // Closed square, miter joins: outer 12x12 minus inner 8x8.
        assert!((area(&stroke_mesh(&rect, &style(2.0), 0.1)) - 80.0).abs() < 1e-2);
        assert!(stroke_mesh(&rect, &style(0.0), 0.1).is_empty());
    }

    #[test]
    fn open_paths_fill_as_closed() {
        let mut path = PathData::default();
        path.move_to([0.0, 0.0]);
        path.line_to([10.0, 0.0]);
        path.line_to([0.0, 10.0]);
        assert!((area(&fill_mesh(&path, 0.1)) - 50.0).abs() < 1e-3);
    }

    #[test]
    fn empty_path_gives_empty_mesh() {
        assert!(fill_mesh(&PathData::default(), 0.1).is_empty());
    }
}
