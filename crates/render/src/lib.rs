//! AniMate rendering: the [`Renderer`] trait, the [`Scene`] that draws an
//! [`Instance`](animate_core::Instance) through it, and the WebGL2 backend.
//!
//! Backends receive an already created graphics context, so this crate has no
//! browser dependency. The Canvas2D backend lives in `animate-render-canvas2d`
//! because it can only be reached through `web-sys`.

mod gl;
mod scene;

pub use animate_geometry::{PathData, Rect};
pub use gl::GlRenderer;
pub use scene::Scene;

use animate_core::{Color, GradientStop, Mat2D, Paint};

/// The color of a gradient at `t` (0 at the start, 1 at the end), for stops
/// sorted by offset. Colors interpolate in straight alpha, like keyframes;
/// before the first stop and after the last one their colors extend. No
/// stops is transparent. Every backend must produce these colors.
pub fn gradient_color(stops: &[GradientStop], t: f32) -> Color {
    let k = stops.partition_point(|s| s.offset <= t);
    match (k.checked_sub(1).map(|j| &stops[j]), stops.get(k)) {
        (Some(a), Some(b)) if b.offset > a.offset => a
            .color
            .lerp(b.color, (t - a.offset) / (b.offset - a.offset)),
        (_, Some(b)) => b.color,
        (Some(a), None) => a.color,
        (None, None) => Color::TRANSPARENT,
    }
}

/// A path created with [`Renderer::create_path`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PathId(pub u32);

/// A drawing backend.
///
/// Resources (paths) are retained; drawing is immediate. Coordinates passed
/// to the drawing calls are device pixels, y down.
pub trait Renderer {
    /// Uploads or caches a path. Paths live until [`Renderer::delete_path`].
    fn create_path(&mut self, path: &PathData) -> PathId;

    fn delete_path(&mut self, path: PathId);

    /// Starts a frame on a `width` x `height` device-pixel surface, cleared to
    /// transparent.
    fn begin_frame(&mut self, width: u32, height: u32);

    /// Fills `path` (or strokes it, when `paint.stroke` is set) after mapping
    /// it to device pixels with `transform`. `stops` are the paint's gradient
    /// stops (empty for solid paints). Colors are straight alpha; `opacity`
    /// multiplies the result.
    fn draw_path(
        &mut self,
        path: PathId,
        transform: &Mat2D,
        paint: &Paint,
        stops: &[GradientStop],
        opacity: f32,
    );

    /// Redirects drawing into a transparent offscreen layer covering `bounds`
    /// (device pixels, whole numbers, inside the surface). Drawing outside
    /// `bounds` is clipped. Layers nest.
    fn push_layer(&mut self, bounds: Rect, opacity: f32);

    /// Composites the innermost layer onto what is below it with the opacity
    /// given to [`Renderer::push_layer`].
    fn pop_layer(&mut self);

    /// Intersects the clip with the fill area of `path` (using its fill rule)
    /// mapped to device pixels with `transform`, until the matching
    /// [`Renderer::pop_clip`]. Clips and layers nest in any order as long as
    /// they are properly bracketed; a layer composite is clipped by the clips
    /// pushed before the layer. A path that fills nothing hides everything.
    fn push_clip(&mut self, path: PathId, transform: &Mat2D);

    fn pop_clip(&mut self);

    fn end_frame(&mut self);
}
