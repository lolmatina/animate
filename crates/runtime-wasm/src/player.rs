use std::rc::Rc;

use animate_core::{Instance, Mat2D, PlaybackEvent, load_json};
use animate_render::{GlRenderer, Scene};
use animate_render_canvas2d::CanvasRenderer;
use wasm_bindgen::prelude::*;
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, WebGl2RenderingContext, WebGlContextAttributes,
};

/// Interim scaffolding (milestones 2 and 3): plays the first artboard of a
/// file on a canvas with the Canvas2D or WebGL2 backend, scaled to fit and
/// centered. Replaced by the real runtime API (shared engine, scheduler) in
/// milestone 4.
#[wasm_bindgen]
pub struct Player {
    backend: Backend,
    scene: Scene,
    instance: Instance,
    width: u32,
    height: u32,
}

enum Backend {
    Canvas2d(CanvasRenderer),
    WebGl2(Box<GlRenderer>),
}

#[wasm_bindgen]
impl Player {
    /// `renderer` is `"canvas2d"` or `"webgl2"`. A canvas keeps the first
    /// context type it was given, so switching backends needs a new canvas.
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement, json: &str, renderer: &str) -> Result<Player, JsError> {
        let doc = load_json(json).map_err(|e| JsError::new(&e.to_string()))?;
        let artboard = doc
            .artboards
            .first()
            .cloned()
            .ok_or_else(|| JsError::new("file has no artboards"))?;

        let mut backend = match renderer {
            "canvas2d" => Backend::Canvas2d(canvas2d(&canvas)?),
            "webgl2" => Backend::WebGl2(Box::new(webgl2(&canvas)?)),
            other => return Err(JsError::new(&format!("unknown renderer {other:?}"))),
        };
        let scene = match &mut backend {
            Backend::Canvas2d(r) => Scene::new(r, Rc::clone(&artboard)),
            Backend::WebGl2(r) => Scene::new(r.as_mut(), Rc::clone(&artboard)),
        };
        let mut instance = Instance::new(artboard);
        instance.play();
        Ok(Player {
            backend,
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
        let (scene, instance) = (&mut self.scene, &self.instance);
        match &mut self.backend {
            Backend::Canvas2d(r) => scene.draw(r, instance, &view, self.width, self.height),
            Backend::WebGl2(r) => scene.draw(r.as_mut(), instance, &view, self.width, self.height),
        }
        match event {
            None => 0,
            Some(PlaybackEvent::Complete) => 1,
            Some(PlaybackEvent::Loop) => 2,
        }
    }
}

fn canvas2d(canvas: &HtmlCanvasElement) -> Result<CanvasRenderer, JsError> {
    let ctx = canvas
        .get_context("2d")
        .map_err(|_| JsError::new("getContext('2d') threw"))?
        .ok_or_else(|| JsError::new("Canvas2D is not available on this canvas"))?
        .dyn_into::<CanvasRenderingContext2d>()
        .map_err(|_| JsError::new("context is not a CanvasRenderingContext2D"))?;
    CanvasRenderer::new(ctx).map_err(|e| JsError::new(&e))
}

fn webgl2(canvas: &HtmlCanvasElement) -> Result<GlRenderer, JsError> {
    let attributes = WebGlContextAttributes::new();
    attributes.set_alpha(true);
    attributes.set_antialias(true);
    attributes.set_premultiplied_alpha(true);
    attributes.set_stencil(true);
    let ctx = canvas
        .get_context_with_context_options("webgl2", &attributes)
        .map_err(|_| JsError::new("getContext('webgl2') threw"))?
        .ok_or_else(|| JsError::new("WebGL2 is not available on this canvas"))?
        .dyn_into::<WebGl2RenderingContext>()
        .map_err(|_| JsError::new("context is not a WebGL2RenderingContext"))?;
    let gl = glow::Context::from_webgl2_context(ctx);
    GlRenderer::new(gl).map_err(|e| JsError::new(&e))
}
