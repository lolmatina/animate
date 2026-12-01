//! Canvas2D rendering backend for AniMate.
//!
//! - Paths are `Path2D` objects built once in [`Renderer::create_path`].
//! - Fill and stroke styles (CSS color strings, `CanvasGradient`s) are cached
//!   by value, see [`style`].
//! - Each context remembers the state it was last given (transform, alpha,
//!   styles, line settings), so unchanged state is not sent across the wasm
//!   boundary again.
//! - Layers draw into detached, frame-sized `<canvas>` elements pooled per
//!   nesting depth, composited with `globalAlpha` + `drawImage`.
//! - Clips are `save()` + `clip()` on the current target, undone with
//!   `restore()`; the state cache is saved and restored with them.
//!
//! The main canvas is sized by the host (device pixels). Its context state is
//! treated as unknown at the start of every frame, because resizing a canvas
//! resets it.

// Canvas2D only exists in the browser; on native targets (for
// `cargo test --workspace`) this crate compiles to nothing.
#![cfg(target_arch = "wasm32")]

mod style;

use animate_core::{FillRule, GradientStop, Mat2D, Paint, StrokeCap, StrokeJoin, StrokeStyle};
use animate_geometry::Verb;
use animate_render::{PathData, PathId, Rect, Renderer};
use wasm_bindgen::prelude::*;
use web_sys::{CanvasRenderingContext2d, CanvasWindingRule, Document, HtmlCanvasElement, Path2d};

use style::StyleCache;

#[wasm_bindgen]
extern "C" {
    /// A 2D context, seen only through its style setters. web-sys deprecates
    /// its `JsValue` style setters in favor of typed ones; these take a cached
    /// JS string or `CanvasGradient` as is, without copying a Rust string into
    /// JS on every draw.
    type StyleSetters;
    #[wasm_bindgen(method, setter = fillStyle)]
    fn set_fill_style(this: &StyleSetters, value: &JsValue);
    #[wasm_bindgen(method, setter = strokeStyle)]
    fn set_stroke_style(this: &StyleSetters, value: &JsValue);
}

pub struct CanvasRenderer {
    main: Target,
    document: Document,
    paths: Vec<Option<CanvasPath>>,
    free_paths: Vec<u32>,
    styles: StyleCache,
    /// Layer surfaces, one per nesting depth, frame-sized.
    surfaces: Vec<Surface>,
    layers: Vec<Layer>,
    /// The layer depth (target) of each open clip, innermost last.
    clips: Vec<usize>,
    width: u32,
    height: u32,
    frame: u64,
}

struct CanvasPath {
    /// `None` if the browser failed to create the path; it then draws nothing.
    path: Option<Path2d>,
    rule: CanvasWindingRule,
}

struct Surface {
    canvas: HtmlCanvasElement,
    target: Target,
}

struct Layer {
    bounds: Rect,
    opacity: f32,
    /// False when no surface could be created; drawing then goes straight to
    /// the parent target and the opacity is lost (as in the GL backend).
    offscreen: bool,
}

/// A 2D context and the state it was last given (`None` is unknown).
struct Target {
    ctx: CanvasRenderingContext2d,
    state: State,
    /// States saved with `ctx.save()`, restored with `ctx.restore()`.
    saved: Vec<State>,
}

#[derive(Clone, Default)]
struct State {
    transform: Option<[f32; 6]>,
    alpha: Option<f32>,
    fill: Option<u32>,
    stroke: Option<u32>,
    line: Option<StrokeStyle>,
}

impl Target {
    fn new(ctx: CanvasRenderingContext2d) -> Self {
        Self {
            ctx,
            state: State::default(),
            saved: Vec::new(),
        }
    }

    fn save(&mut self) {
        self.ctx.save();
        self.saved.push(self.state.clone());
    }

    fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            self.ctx.restore();
            self.state = state;
        }
    }

    /// Undoes every `save()` still open, e.g. after an unbalanced frame.
    fn restore_all(&mut self) {
        while !self.saved.is_empty() {
            self.restore();
        }
    }

    fn set_transform(&mut self, m: &Mat2D) {
        let t = [m.a, m.b, m.c, m.d, m.e, m.f];
        if self.state.transform != Some(t) {
            let [a, b, c, d, e, f] = t.map(f64::from);
            // Only throws for non-finite values, which callers rule out.
            let _ = self.ctx.set_transform(a, b, c, d, e, f);
            self.state.transform = Some(t);
        }
    }

    /// `alpha` must be in (0, 1]; Canvas2D ignores other values.
    fn set_alpha(&mut self, alpha: f32) {
        if self.state.alpha != Some(alpha) {
            self.ctx.set_global_alpha(alpha.into());
            self.state.alpha = Some(alpha);
        }
    }

    fn set_fill(&mut self, id: u32, value: &JsValue) {
        if self.state.fill != Some(id) {
            self.ctx
                .unchecked_ref::<StyleSetters>()
                .set_fill_style(value);
            self.state.fill = Some(id);
        }
    }

    fn set_stroke(&mut self, id: u32, value: &JsValue, line: &StrokeStyle) {
        if self.state.stroke != Some(id) {
            self.ctx
                .unchecked_ref::<StyleSetters>()
                .set_stroke_style(value);
            self.state.stroke = Some(id);
        }
        let old = self.state.line;
        if old.is_none_or(|o| o.width != line.width) {
            self.ctx.set_line_width(line.width.into());
        }
        if old.is_none_or(|o| o.cap != line.cap) {
            self.ctx.set_line_cap(match line.cap {
                StrokeCap::Butt => "butt",
                StrokeCap::Round => "round",
                StrokeCap::Square => "square",
            });
        }
        if old.is_none_or(|o| o.join != line.join) {
            self.ctx.set_line_join(match line.join {
                StrokeJoin::Miter => "miter",
                StrokeJoin::Round => "round",
                StrokeJoin::Bevel => "bevel",
            });
        }
        if old.is_none_or(|o| o.miter_limit != line.miter_limit) {
            // Limits below 1 behave like 1; the GL backend clamps the same way.
            self.ctx.set_miter_limit(line.miter_limit.max(1.0).into());
        }
        self.state.line = Some(*line);
    }
}

impl CanvasRenderer {
    /// Draws with `ctx`, which must belong to a `<canvas>` element (layer
    /// surfaces are created in that element's document).
    pub fn new(ctx: CanvasRenderingContext2d) -> Result<Self, String> {
        let document = ctx
            .canvas()
            .and_then(|canvas| canvas.owner_document())
            .ok_or("the 2D context has no canvas element")?;
        Ok(Self {
            main: Target::new(ctx),
            document,
            paths: Vec::new(),
            free_paths: Vec::new(),
            styles: StyleCache::new(),
            surfaces: Vec::new(),
            layers: Vec::new(),
            clips: Vec::new(),
            width: 1,
            height: 1,
            frame: 0,
        })
    }

    /// Number of layers drawing into their own surface.
    fn depth(&self) -> usize {
        self.layers.iter().filter(|l| l.offscreen).count()
    }

    /// Makes sure a frame-sized surface exists at `depth`. Returns false if
    /// one could not be created.
    fn ensure_surface(&mut self, depth: usize) -> bool {
        let (width, height) = (self.width, self.height);
        if let Some(surface) = self.surfaces.get_mut(depth) {
            if surface.canvas.width() != width || surface.canvas.height() != height {
                // Resizing clears the canvas and resets its context state.
                surface.canvas.set_width(width);
                surface.canvas.set_height(height);
                surface.target.state = State::default();
                surface.target.saved.clear();
            }
            return true;
        }
        match self.create_surface() {
            Some(surface) => {
                self.surfaces.push(surface);
                true
            }
            None => false,
        }
    }

    fn create_surface(&self) -> Option<Surface> {
        let canvas: HtmlCanvasElement = self
            .document
            .create_element("canvas")
            .ok()?
            .dyn_into()
            .ok()?;
        canvas.set_width(self.width);
        canvas.set_height(self.height);
        let ctx: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
        Some(Surface {
            canvas,
            target: Target::new(ctx),
        })
    }
}

/// The target drawing goes to when `depth` layers have their own surface.
fn target_at<'a>(
    main: &'a mut Target,
    surfaces: &'a mut [Surface],
    depth: usize,
) -> &'a mut Target {
    match depth.checked_sub(1) {
        Some(d) => &mut surfaces[d].target,
        None => main,
    }
}

impl Renderer for CanvasRenderer {
    fn create_path(&mut self, data: &PathData) -> PathId {
        let path = Path2d::new().ok();
        if let Some(path) = &path {
            let mut points = data.points.iter().map(|p| p.map(f64::from));
            for verb in &data.verbs {
                match verb {
                    Verb::Move => {
                        if let Some([x, y]) = points.next() {
                            path.move_to(x, y);
                        }
                    }
                    Verb::Line => {
                        if let Some([x, y]) = points.next() {
                            path.line_to(x, y);
                        }
                    }
                    Verb::Cubic => {
                        if let (Some(c1), Some(c2), Some(p)) =
                            (points.next(), points.next(), points.next())
                        {
                            path.bezier_curve_to(c1[0], c1[1], c2[0], c2[1], p[0], p[1]);
                        }
                    }
                    Verb::Close => path.close_path(),
                }
            }
        }
        let path = CanvasPath {
            path,
            rule: match data.fill_rule {
                FillRule::Nonzero => CanvasWindingRule::Nonzero,
                FillRule::Evenodd => CanvasWindingRule::Evenodd,
            },
        };
        match self.free_paths.pop() {
            Some(id) => {
                self.paths[id as usize] = Some(path);
                PathId(id)
            }
            None => {
                self.paths.push(Some(path));
                PathId(self.paths.len() as u32 - 1)
            }
        }
    }

    fn delete_path(&mut self, path: PathId) {
        if let Some(slot) = self.paths.get_mut(path.0 as usize) {
            if slot.take().is_some() {
                self.free_paths.push(path.0);
            }
        }
    }

    fn begin_frame(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.frame += 1;
        self.layers.clear();
        self.clips.clear();
        self.main.restore_all();
        for surface in &mut self.surfaces {
            surface.target.restore_all();
        }
        // The host may have resized the canvas, which resets its state.
        self.main.state = State::default();
        self.main.set_transform(&Mat2D::IDENTITY);
        self.main
            .ctx
            .clear_rect(0.0, 0.0, self.width.into(), self.height.into());
    }

    fn draw_path(
        &mut self,
        path: PathId,
        transform: &Mat2D,
        paint: &Paint,
        stops: &[GradientStop],
        opacity: f32,
    ) {
        // Canvas2D silently ignores non-finite or out-of-range values and
        // would keep the previous state; skip such draws instead.
        if opacity.is_nan() || opacity <= 0.0 {
            return;
        }
        let m = transform;
        if ![m.a, m.b, m.c, m.d, m.e, m.f].iter().all(|v| v.is_finite()) {
            return;
        }
        if let Some(stroke) = &paint.stroke {
            if !(stroke.width > 0.0 && stroke.width.is_finite()) {
                return;
            }
        }
        let Some(CanvasPath {
            path: Some(path2d),
            rule,
        }) = self.paths.get(path.0 as usize).and_then(Option::as_ref)
        else {
            return;
        };
        let depth = self.depth();
        let target = target_at(&mut self.main, &mut self.surfaces, depth);
        let Some((id, style)) = self.styles.get(&target.ctx, &paint.kind, stops, self.frame) else {
            return;
        };
        target.set_transform(transform);
        target.set_alpha(opacity.min(1.0));
        match &paint.stroke {
            None => {
                target.set_fill(id, style);
                target.ctx.fill_with_path_2d_and_winding(path2d, *rule);
            }
            Some(line) => {
                target.set_stroke(id, style, line);
                target.ctx.stroke_with_path(path2d);
            }
        }
    }

    fn push_layer(&mut self, bounds: Rect, opacity: f32) {
        let depth = self.depth();
        let offscreen = self.ensure_surface(depth);
        if offscreen {
            // Clear only the area that will be composited; whatever an earlier
            // layer left outside it is never read.
            let target = &mut self.surfaces[depth].target;
            target.set_transform(&Mat2D::IDENTITY);
            target.ctx.clear_rect(
                bounds.min[0].into(),
                bounds.min[1].into(),
                bounds.width().into(),
                bounds.height().into(),
            );
        }
        self.layers.push(Layer {
            bounds,
            opacity,
            offscreen,
        });
    }

    fn pop_layer(&mut self) {
        let Some(layer) = self.layers.pop() else {
            return;
        };
        let b = layer.bounds;
        if !layer.offscreen || b.is_empty() || layer.opacity.is_nan() || layer.opacity <= 0.0 {
            return;
        }
        let depth = self.depth();
        let (below, rest) = self.surfaces.split_at_mut(depth);
        let source = &rest[0].canvas;
        let parent = target_at(&mut self.main, below, depth);
        parent.set_transform(&Mat2D::IDENTITY);
        parent.set_alpha(layer.opacity.min(1.0));
        // Same rectangle in source and destination at whole pixels: a 1:1
        // copy, so drawing outside the bounds is clipped and no resampling
        // happens.
        let [x, y, w, h] = [b.min[0], b.min[1], b.width(), b.height()].map(f64::from);
        let _ = parent
            .ctx
            .draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                source, x, y, w, h, x, y, w, h,
            );
    }

    fn push_clip(&mut self, path: PathId, transform: &Mat2D) {
        let depth = self.depth();
        self.clips.push(depth);
        let target = target_at(&mut self.main, &mut self.surfaces, depth);
        target.save();
        let m = transform;
        let drawable = [m.a, m.b, m.c, m.d, m.e, m.f].iter().all(|v| v.is_finite());
        match self.paths.get(path.0 as usize).and_then(Option::as_ref) {
            Some(CanvasPath {
                path: Some(path2d),
                rule,
            }) if drawable => {
                target.set_transform(transform);
                target.ctx.clip_with_path_2d_and_winding(path2d, *rule);
            }
            // Clip to nothing, like a path that fills nothing.
            _ => {
                if let Ok(empty) = Path2d::new() {
                    target.ctx.clip_with_path_2d(&empty);
                }
            }
        }
    }

    fn pop_clip(&mut self) {
        if let Some(depth) = self.clips.pop() {
            target_at(&mut self.main, &mut self.surfaces, depth).restore();
        }
    }

    fn end_frame(&mut self) {}
}

impl Drop for CanvasRenderer {
    fn drop(&mut self) {
        // Release the surfaces' pixel memory now rather than at garbage
        // collection.
        for surface in &self.surfaces {
            surface.canvas.set_width(0);
            surface.canvas.set_height(0);
        }
    }
}
