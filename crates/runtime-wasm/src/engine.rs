use std::rc::Rc;

use animate_core::{
    Alignment, Document, Fit, Instance, Mat2D, PlaybackEvent, fit_transform, load_json,
};
use animate_render::{GlRenderer, Scene};
use animate_render_canvas2d::CanvasRenderer;
use wasm_bindgen::prelude::*;
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, WebGl2RenderingContext, WebGlContextAttributes,
};

/// Event kinds in the array returned by [`Engine::take_events`].
const EVENT_COMPLETE: u32 = 1;
const EVENT_LOOP: u32 = 2;

/// All loaded files and instances of a page. JS holds plain `u32` handles;
/// the scheduler calls [`Engine::tick`] once per animation frame.
#[wasm_bindgen]
pub struct Engine {
    files: Vec<Option<Document>>,
    instances: Vec<Option<Slot>>,
    /// `[instance, kind]` pairs since the last `take_events`.
    events: Vec<u32>,
}

struct Slot {
    backend: Backend,
    scene: Scene,
    instance: Instance,
    fit: Fit,
    alignment: Alignment,
    /// Surface size in device pixels.
    width: u32,
    height: u32,
    pixel_ratio: f32,
    view: Mat2D,
    /// Visible on screen; inactive instances neither advance nor render.
    active: bool,
    /// Must render even if the instance itself did not change (resize,
    /// layout, creation).
    dirty: bool,
}

enum Backend {
    Canvas2d(CanvasRenderer),
    WebGl2(Box<GlRenderer>),
}

impl Slot {
    fn update_view(&mut self) {
        let artboard = self.instance.artboard();
        self.view = fit_transform(
            self.fit,
            self.alignment,
            [artboard.width, artboard.height],
            [self.width as f32, self.height as f32],
            self.pixel_ratio,
        );
        self.dirty = true;
    }

    /// Renders if anything changed. Returns whether it drew.
    fn draw(&mut self) -> bool {
        if !(self.dirty || self.instance.needs_redraw()) || self.width == 0 || self.height == 0 {
            return false;
        }
        let (scene, instance, view) = (&mut self.scene, &self.instance, &self.view);
        match &mut self.backend {
            Backend::Canvas2d(r) => scene.draw(r, instance, view, self.width, self.height),
            Backend::WebGl2(r) => scene.draw(r.as_mut(), instance, view, self.width, self.height),
        }
        self.instance.clear_redraw();
        self.dirty = false;
        true
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Engine {
        Engine {
            files: Vec::new(),
            instances: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Parses and validates a file. Returns its handle.
    pub fn load_file(&mut self, json: &str) -> Result<u32, JsError> {
        let doc = load_json(json).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(insert(&mut self.files, doc))
    }

    /// Releases a file. Instances created from it keep working (they share
    /// its artboards).
    pub fn free_file(&mut self, file: u32) {
        if let Some(slot) = self.files.get_mut(file as usize) {
            *slot = None;
        }
    }

    /// Creates a paused instance of `artboard` (default: the first one) of
    /// `file`, drawing on `canvas`. `renderer` is `"canvas2d"` or `"webgl2"`;
    /// WebGL2 falls back to Canvas2D when unavailable (see
    /// [`Engine::renderer`]).
    pub fn create_instance(
        &mut self,
        file: u32,
        artboard: Option<String>,
        canvas: &HtmlCanvasElement,
        renderer: &str,
    ) -> Result<u32, JsError> {
        let doc = self
            .files
            .get(file as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| JsError::new("invalid file handle"))?;
        let artboard = match &artboard {
            None => doc.artboards.first(),
            Some(name) => doc.artboards.iter().find(|a| &a.name == name),
        }
        .cloned()
        .ok_or_else(|| match &artboard {
            None => JsError::new("file has no artboards"),
            Some(name) => JsError::new(&format!("no artboard named {name:?}")),
        })?;

        let mut backend = match renderer {
            "canvas2d" => Backend::Canvas2d(canvas2d(canvas)?),
            "webgl2" => match webgl2(canvas) {
                Some(gl) => Backend::WebGl2(Box::new(gl)),
                None => Backend::Canvas2d(canvas2d(canvas)?),
            },
            other => return Err(JsError::new(&format!("unknown renderer {other:?}"))),
        };
        let scene = match &mut backend {
            Backend::Canvas2d(r) => Scene::new(r, Rc::clone(&artboard)),
            Backend::WebGl2(r) => Scene::new(r.as_mut(), Rc::clone(&artboard)),
        };
        let slot = Slot {
            backend,
            scene,
            instance: Instance::new(artboard),
            fit: Fit::default(),
            alignment: Alignment::default(),
            width: 0,
            height: 0,
            pixel_ratio: 1.0,
            view: Mat2D::IDENTITY,
            active: true,
            dirty: true,
        };
        Ok(insert(&mut self.instances, slot))
    }

    pub fn destroy_instance(&mut self, id: u32) {
        let Some(slot) = self.instances.get_mut(id as usize).and_then(Option::take) else {
            return;
        };
        let Slot {
            mut backend, scene, ..
        } = slot;
        match &mut backend {
            Backend::Canvas2d(r) => scene.destroy(r),
            Backend::WebGl2(r) => scene.destroy(r.as_mut()),
        }
    }

    /// The backend in use: `"canvas2d"` or `"webgl2"`.
    pub fn renderer(&self, id: u32) -> String {
        match self.slot(id).map(|s| &s.backend) {
            Some(Backend::WebGl2(_)) => "webgl2".into(),
            _ => "canvas2d".into(),
        }
    }

    /// Artboard size, `[width, height]`.
    pub fn artboard_size(&self, id: u32) -> Vec<f32> {
        self.slot(id).map_or_else(Vec::new, |s| {
            let a = s.instance.artboard();
            vec![a.width, a.height]
        })
    }

    /// Animation names, in file order.
    pub fn animations(&self, id: u32) -> Vec<String> {
        self.slot(id).map_or_else(Vec::new, |s| {
            let a = s.instance.artboard();
            a.animations.iter().map(|a| a.name.clone()).collect()
        })
    }

    /// The current animation's name, if any.
    pub fn animation(&self, id: u32) -> Option<String> {
        let s = self.slot(id)?;
        let index = s.instance.animation()?;
        Some(s.instance.artboard().animations[index].name.clone())
    }

    /// Switches to the animation named `name` at time 0, keeping the play
    /// state.
    pub fn set_animation(&mut self, id: u32, name: &str) -> Result<(), JsError> {
        let Some(s) = self.slot_mut(id) else {
            return Ok(());
        };
        let index = s
            .instance
            .artboard()
            .animations
            .iter()
            .position(|a| a.name == name)
            .ok_or_else(|| JsError::new(&format!("no animation named {name:?}")))?;
        s.instance.set_animation(index);
        Ok(())
    }

    pub fn play(&mut self, id: u32) {
        if let Some(s) = self.slot_mut(id) {
            s.instance.play();
        }
    }

    pub fn pause(&mut self, id: u32) {
        if let Some(s) = self.slot_mut(id) {
            s.instance.pause();
        }
    }

    /// Pauses and returns to time 0.
    pub fn stop(&mut self, id: u32) {
        if let Some(s) = self.slot_mut(id) {
            s.instance.stop();
        }
    }

    pub fn seek(&mut self, id: u32, seconds: f32) {
        if let Some(s) = self.slot_mut(id) {
            s.instance.seek(seconds);
        }
    }

    pub fn is_playing(&self, id: u32) -> bool {
        self.slot(id).is_some_and(|s| s.instance.is_playing())
    }

    /// Current time in seconds.
    pub fn time(&self, id: u32) -> f32 {
        self.slot(id).map_or(0.0, |s| s.instance.time())
    }

    /// Sets fit and alignment by their API names.
    pub fn set_layout(&mut self, id: u32, fit: &str, alignment: &str) -> Result<(), JsError> {
        let fit =
            Fit::from_name(fit).ok_or_else(|| JsError::new(&format!("unknown fit {fit:?}")))?;
        let alignment = Alignment::from_name(alignment)
            .ok_or_else(|| JsError::new(&format!("unknown alignment {alignment:?}")))?;
        if let Some(s) = self.slot_mut(id) {
            s.fit = fit;
            s.alignment = alignment;
            s.update_view();
        }
        Ok(())
    }

    /// Sets the surface size in device pixels and the device pixel ratio.
    /// The host sizes the canvas backing store itself.
    pub fn set_size(&mut self, id: u32, width: u32, height: u32, pixel_ratio: f32) {
        if let Some(s) = self.slot_mut(id) {
            s.width = width;
            s.height = height;
            s.pixel_ratio = if pixel_ratio > 0.0 { pixel_ratio } else { 1.0 };
            s.update_view();
        }
    }

    /// Marks an instance on or off screen.
    pub fn set_active(&mut self, id: u32, active: bool) {
        if let Some(s) = self.slot_mut(id) {
            s.active = active;
        }
    }

    /// Renders one instance now if anything changed (for example right after
    /// a resize, so the cleared canvas is never shown).
    pub fn draw(&mut self, id: u32) {
        if let Some(s) = self.slot_mut(id) {
            s.draw();
        }
    }

    /// Advances every active, playing instance by `dt` seconds and renders
    /// every active instance that changed. Returns the number of active
    /// instances still playing; when it is 0 the host can stop its frame
    /// loop until something changes.
    pub fn tick(&mut self, dt: f32) -> u32 {
        let mut playing = 0;
        for (id, slot) in self.instances.iter_mut().enumerate() {
            let Some(s) = slot.as_mut().filter(|s| s.active) else {
                continue;
            };
            match s.instance.advance(dt) {
                Some(PlaybackEvent::Complete) => self.events.extend([id as u32, EVENT_COMPLETE]),
                Some(PlaybackEvent::Loop) => self.events.extend([id as u32, EVENT_LOOP]),
                None => {}
            }
            s.draw();
            if s.instance.is_playing() {
                playing += 1;
            }
        }
        playing
    }

    /// Events since the last call, as `[instance, kind]` pairs (kind 1 is
    /// `complete`, 2 is `loop`).
    pub fn take_events(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.events)
    }
}

impl Engine {
    fn slot(&self, id: u32) -> Option<&Slot> {
        self.instances.get(id as usize).and_then(Option::as_ref)
    }

    fn slot_mut(&mut self, id: u32) -> Option<&mut Slot> {
        self.instances.get_mut(id as usize).and_then(Option::as_mut)
    }
}

/// Stores `value` in the first free slot. Returns its index.
fn insert<T>(slots: &mut Vec<Option<T>>, value: T) -> u32 {
    match slots.iter().position(Option::is_none) {
        Some(i) => {
            slots[i] = Some(value);
            i as u32
        }
        None => {
            slots.push(Some(value));
            slots.len() as u32 - 1
        }
    }
}

fn canvas2d(canvas: &HtmlCanvasElement) -> Result<CanvasRenderer, JsError> {
    let ctx = canvas
        .get_context("2d")
        .map_err(|_| JsError::new("getContext('2d') threw"))?
        .ok_or_else(|| {
            JsError::new("Canvas2D is not available (the canvas already has another context type)")
        })?
        .dyn_into::<CanvasRenderingContext2d>()
        .map_err(|_| JsError::new("context is not a CanvasRenderingContext2D"))?;
    CanvasRenderer::new(ctx).map_err(|e| JsError::new(&e))
}

/// `None` when WebGL2 is unavailable. A failed `getContext` leaves the canvas
/// without a context, so Canvas2D can still be used.
fn webgl2(canvas: &HtmlCanvasElement) -> Option<GlRenderer> {
    let attributes = WebGlContextAttributes::new();
    attributes.set_alpha(true);
    attributes.set_antialias(true);
    attributes.set_premultiplied_alpha(true);
    attributes.set_stencil(true);
    let ctx = canvas
        .get_context_with_context_options("webgl2", &attributes)
        .ok()??
        .dyn_into::<WebGl2RenderingContext>()
        .ok()?;
    GlRenderer::new(glow::Context::from_webgl2_context(ctx)).ok()
}
