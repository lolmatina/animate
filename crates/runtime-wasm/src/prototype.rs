use std::f32::consts::TAU;

use animate_core::{Color, Mat2D};
use animate_render::{GlRenderer, Renderer};
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

const BACKGROUND: Color = Color::rgba(0.07, 0.07, 0.09, 1.0);

/// Phase 0 prototype: a rotating, pulsing, color-shifting rectangle.
///
/// The host drives it: it calls [`Prototype::frame`] from its
/// `requestAnimationFrame` loop and [`Prototype::resize`] when the canvas
/// backing size changes.
#[wasm_bindgen]
pub struct Prototype {
    renderer: GlRenderer,
    width: u32,
    height: u32,
}

#[wasm_bindgen]
impl Prototype {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Result<Prototype, JsError> {
        let ctx = canvas
            .get_context("webgl2")
            .map_err(|_| JsError::new("getContext('webgl2') threw"))?
            .ok_or_else(|| JsError::new("WebGL2 is not available"))?
            .dyn_into::<WebGl2RenderingContext>()
            .map_err(|_| JsError::new("context is not a WebGL2RenderingContext"))?;
        let gl = glow::Context::from_webgl2_context(ctx);
        let renderer = GlRenderer::new(gl).map_err(|e| JsError::new(&e))?;
        Ok(Prototype {
            renderer,
            width: canvas.width(),
            height: canvas.height(),
        })
    }

    /// Sets the drawing size in device pixels.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    /// Renders the frame at `time_ms` (a `requestAnimationFrame` timestamp).
    pub fn frame(&mut self, time_ms: f64) {
        // Wrap to keep f32 precision over long sessions (period of all motions below: 20 s).
        let t = ((time_ms / 1000.0) % 20.0) as f32;
        let (w, h) = (self.width as f32, self.height as f32);

        let size = w.min(h) * 0.35;
        let angle = t * TAU / 4.0; // one turn per 4 s
        let pulse = 1.0 + 0.1 * (t * TAU / 2.0).sin(); // 2 s period
        let color = Color::from_hsl(t * 18.0, 0.75, 0.6); // full hue cycle per 20 s

        let transform = Mat2D::translate(w / 2.0, h / 2.0)
            * Mat2D::rotate(angle)
            * Mat2D::scale(pulse, pulse)
            * Mat2D::translate(-size / 2.0, -size / 2.0);

        self.renderer
            .begin_frame(self.width, self.height, BACKGROUND);
        self.renderer.fill_rect(transform, size, size, color);
        self.renderer.end_frame();
    }
}
