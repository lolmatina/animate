use std::rc::Rc;

use animate_core::{Instance, Mat2D, PlaybackEvent, load_json};
use animate_render::{GlRenderer, Scene};
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext, WebGlContextAttributes};

/// Milestone 2 scaffolding: plays the first artboard of a file on a WebGL2
/// canvas, scaled to fit and centered. Replaced by the real runtime API
/// (shared engine, scheduler, Canvas2D default) in milestone 4.
#[wasm_bindgen]
pub struct Player {
    renderer: GlRenderer,
    scene: Scene,
    instance: Instance,
    width: u32,
    height: u32,
}

#[wasm_bindgen]
impl Player {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement, json: &str) -> Result<Player, JsError> {
        let doc = load_json(json).map_err(|e| JsError::new(&e.to_string()))?;
        let artboard = doc
            .artboards
            .first()
            .cloned()
            .ok_or_else(|| JsError::new("file has no artboards"))?;

        let attributes = WebGlContextAttributes::new();
        attributes.set_alpha(true);
        attributes.set_antialias(true);
        attributes.set_premultiplied_alpha(true);
        attributes.set_stencil(true);
        let ctx = canvas
            .get_context_with_context_options("webgl2", &attributes)
            .map_err(|_| JsError::new("getContext('webgl2') threw"))?
            .ok_or_else(|| JsError::new("WebGL2 is not available"))?
            .dyn_into::<WebGl2RenderingContext>()
            .map_err(|_| JsError::new("context is not a WebGL2RenderingContext"))?;
        let gl = glow::Context::from_webgl2_context(ctx);
        let mut renderer = GlRenderer::new(gl).map_err(|e| JsError::new(&e))?;
        let scene = Scene::new(&mut renderer, Rc::clone(&artboard));
        let mut instance = Instance::new(artboard);
        instance.play();
        Ok(Player {
            renderer,
            scene,
            instance,
            width: canvas.width(),
            height: canvas.height(),
        })
    }

    /// Animation names, in file order.
    pub fn animations(&self) -> Vec<String> {
        let artboard = self.instance.artboard();
        artboard.animations.iter().map(|a| a.name.clone()).collect()
    }

    /// Switches animation and starts playing it.
    pub fn play(&mut self, index: usize) {
        self.instance.set_animation(index);
        self.instance.play();
    }

    /// Sets the drawing size in device pixels.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    /// Advances by `dt` seconds and draws. Returns 1 when a one-shot
    /// animation completed, 2 when a looping one wrapped, otherwise 0.
    pub fn frame(&mut self, dt: f32) -> u32 {
        let event = self.instance.advance(dt);
        let artboard = self.instance.artboard();
        let (w, h) = (self.width as f32, self.height as f32);
        let scale = (w / artboard.width).min(h / artboard.height);
        let view = Mat2D::translate(
            (w - artboard.width * scale) / 2.0,
            (h - artboard.height * scale) / 2.0,
        ) * Mat2D::scale(scale, scale);
        self.scene.draw(
            &mut self.renderer,
            &self.instance,
            &view,
            self.width,
            self.height,
        );
        match event {
            None => 0,
            Some(PlaybackEvent::Complete) => 1,
            Some(PlaybackEvent::Loop) => 2,
        }
    }
}
