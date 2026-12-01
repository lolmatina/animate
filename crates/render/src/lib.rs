//! AniMate rendering: the [`Renderer`] trait and its backends.
//!
//! Backends receive an already created graphics context, so this crate has no
//! browser dependency. The WASM bindings create the WebGL2 context and pass it in.

mod gl;

pub use gl::GlRenderer;

use animate_core::{Color, Mat2D};

/// A drawing backend.
///
/// Phase 0 note: this API is provisional and only covers what the prototype
/// needs. Paths, paints and clipping arrive in phase 1.
pub trait Renderer {
    /// Starts a frame with a drawing surface of `width` x `height` device pixels.
    fn begin_frame(&mut self, width: u32, height: u32, clear: Color);

    /// Fills the rectangle `(0, 0, width, height)` transformed by `transform`.
    fn fill_rect(&mut self, transform: Mat2D, width: f32, height: f32, color: Color);

    fn end_frame(&mut self);
}
