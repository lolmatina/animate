use std::collections::HashMap;

use animate_core::{Mat2D, Paint, PaintKind, StrokeStyle};
use animate_editor::{
    ArtboardKey, Editor, Pointer, Rgba8, RulerItem, RulerRole, SnapSettings, Tool, Workspace,
};
use animate_render::{GlRenderer, Rect, Renderer, Scene};
use wasm_bindgen::prelude::*;
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, WebGl2RenderingContext, WebGlContextAttributes,
};

/// Modifier bits of the `flags` argument of the pointer calls.
const SHIFT: u32 = 1;
const ALT: u32 = 2;
/// Ctrl, or Cmd on macOS.
const CTRL: u32 = 4;
const MIDDLE: u32 = 8;

/// The editor and its canvas. JS owns the frame loop, sizes the canvas
/// backing store, and forwards pointer, wheel and keyboard input.
#[wasm_bindgen]
pub struct EditorApp {
    ws: Workspace,
    gl: GlRenderer,
    /// Per artboard: the projection revision the scene was built for.
    scenes: HashMap<ArtboardKey, (u64, Scene)>,
    /// Surface size in device pixels.
    width: u32,
    height: u32,
    pixel_ratio: f32,
    /// The top and left ruler canvases (sized by the host).
    rulers: Option<[CanvasRenderingContext2d; 2]>,
    ruler_theme: RulerTheme,
}

/// Ruler colors (CSS colors from the app's theme) and font.
struct RulerTheme {
    background: String,
    border: String,
    tick: String,
    text: String,
    selection: String,
    font: String,
}

impl Default for RulerTheme {
    fn default() -> Self {
        Self {
            background: "#1c1c1f".into(),
            border: "#2e2e33".into(),
            tick: "#5c5f6a".into(),
            text: "#9a9ca5".into(),
            selection: "rgba(56,139,253,0.25)".into(),
            font: "10px sans-serif".into(),
        }
    }
}

impl RulerTheme {
    fn color(&self, role: RulerRole) -> &str {
        match role {
            RulerRole::Background => &self.background,
            RulerRole::Border => &self.border,
            RulerRole::Tick => &self.tick,
            RulerRole::Text => &self.text,
            RulerRole::Selection => &self.selection,
        }
    }
}

fn js_err(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

/// Checks that a project or runtime file opens, without opening it. The
/// error is the loader's message (for example a newer format version).
#[wasm_bindgen]
pub fn check_file(json: &str) -> Result<(), JsError> {
    Editor::open(json).map(drop).map_err(js_err)
}

#[wasm_bindgen]
impl EditorApp {
    /// Opens a project or runtime file on `canvas`. Fails when WebGL2 is not
    /// available or the file does not load.
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: &HtmlCanvasElement, json: &str) -> Result<EditorApp, JsError> {
        let editor = Editor::open(json).map_err(js_err)?;
        let gl = webgl2(canvas).ok_or_else(|| JsError::new("WebGL2 is not available"))?;
        Ok(EditorApp {
            ws: Workspace::new(editor),
            gl,
            scenes: HashMap::new(),
            width: 0,
            height: 0,
            pixel_ratio: 1.0,
            rulers: None,
            ruler_theme: RulerTheme::default(),
        })
    }

    /// Replaces the document. On error the current one stays.
    pub fn open(&mut self, json: &str) -> Result<(), JsError> {
        let editor = Editor::open(json).map_err(js_err)?;
        for (_, (_, scene)) in self.scenes.drain() {
            scene.destroy(&mut self.gl);
        }
        let viewport = self.ws.viewport();
        let (snapping, rulers) = (self.ws.snapping, self.ws.rulers());
        self.ws = Workspace::new(editor);
        self.ws.snapping = snapping;
        self.ws.set_rulers(rulers);
        self.ws.set_viewport(viewport[0], viewport[1]);
        Ok(())
    }

    /// The project file (with editor data); marks the document saved.
    pub fn save(&mut self) -> String {
        self.ws.editor.save()
    }

    /// The project file, without marking it saved (autosave).
    pub fn project(&self) -> String {
        self.ws.editor.project_json()
    }

    /// Expands or collapses a layer (editor state, not an undo step).
    pub fn set_expanded(&mut self, node: &str, expanded: bool) {
        self.ws.set_expanded_json(node, expanded);
    }

    /// The runtime file, checked with the runtime's loader.
    pub fn export(&self) -> Result<String, JsError> {
        self.ws.editor.export().map_err(js_err)
    }

    /// Sets the canvas backing store size (device pixels, as the host set
    /// it) and the device pixel ratio. The viewport in CSS pixels follows.
    pub fn set_size(&mut self, width: u32, height: u32, pixel_ratio: f32) {
        self.pixel_ratio = if pixel_ratio > 0.0 { pixel_ratio } else { 1.0 };
        self.width = width;
        self.height = height;
        self.ws.set_viewport(
            width as f32 / self.pixel_ratio,
            height as f32 / self.pixel_ratio,
        );
    }

    /// Draws the canvas if anything changed. Returns whether it drew.
    pub fn frame(&mut self) -> bool {
        if !self.ws.needs_render() || self.width == 0 || self.height == 0 {
            return false;
        }
        self.sync_scenes();
        self.draw();
        self.draw_rulers();
        self.ws.rendered();
        true
    }

    // ---- Input (screen coordinates: CSS px from the canvas's top-left) ----

    pub fn pointer_down(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.pointer_down(pointer(x, y, flags));
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.pointer_move(pointer(x, y, flags));
    }

    pub fn pointer_up(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.pointer_up(pointer(x, y, flags));
    }

    /// A wheel event in CSS px; `zoom` for Ctrl/Cmd+wheel and pinch.
    pub fn wheel(&mut self, dx: f32, dy: f32, zoom: bool, x: f32, y: f32) {
        self.ws.wheel(dx, dy, zoom, [x, y]);
    }

    /// A right-click: selects what is under the pointer as needed and
    /// returns whether to show the selection's context menu.
    pub fn context_menu(&mut self, x: f32, y: f32, flags: u32) -> bool {
        self.ws.context_menu(pointer(x, y, flags))
    }

    /// A double click (path editing, entering groups).
    pub fn double_click(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.double_click(pointer(x, y, flags));
    }

    /// The cursor for the pointer at `(x, y)`: `default`, `move`, `grab`,
    /// `grabbing`, `rotate`, `crosshair`, `pen`, `pen-close`, `pen-add`,
    /// `pen-remove`, or `resize:<angle>` (degrees, 0 horizontal).
    pub fn cursor(&self, x: f32, y: f32) -> String {
        self.ws.cursor([x, y]).name()
    }

    pub fn is_dragging(&self) -> bool {
        self.ws.is_dragging()
    }

    /// Space held (pan with the select tool).
    pub fn set_space(&mut self, down: bool) {
        if self.ws.space != down {
            self.ws.space = down;
            self.ws.mark_view_changed();
        }
    }

    /// `"select"`, `"hand"`, `"rect"`, `"ellipse"` or `"pen"`.
    pub fn set_tool(&mut self, tool: &str) -> Result<(), JsError> {
        let tool =
            Tool::from_name(tool).ok_or_else(|| JsError::new(&format!("unknown tool {tool:?}")))?;
        self.ws.set_tool(tool);
        Ok(())
    }

    /// Snapping switches (kept per browser by the host).
    pub fn set_snapping(&mut self, pixels: bool, objects: bool) {
        self.ws.snapping = SnapSettings { pixels, objects };
    }

    /// Shows or hides the rulers (presses on them drag out guides).
    pub fn set_rulers(&mut self, shown: bool) {
        self.ws.set_rulers(shown);
    }

    /// The ruler canvases, top and left; their size is set by the host
    /// (device px: viewport length × ratio by `RULER_SIZE` × ratio).
    pub fn set_ruler_canvases(
        &mut self,
        top: &HtmlCanvasElement,
        left: &HtmlCanvasElement,
    ) -> Result<(), JsError> {
        let context = |c: &HtmlCanvasElement| {
            c.get_context("2d")
                .ok()
                .flatten()
                .and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok())
                .ok_or_else(|| JsError::new("Canvas2D is not available"))
        };
        self.rulers = Some([context(top)?, context(left)?]);
        self.ws.mark_view_changed();
        Ok(())
    }

    /// Ruler colors (any CSS color) and font, from the app's theme.
    pub fn set_ruler_theme(
        &mut self,
        background: String,
        border: String,
        tick: String,
        text: String,
        selection: String,
        font: String,
    ) {
        self.ruler_theme = RulerTheme {
            background,
            border,
            tick,
            text,
            selection,
            font,
        };
        self.ws.mark_view_changed();
    }

    /// Enter: ends the pen's contour, or enters or leaves path editing.
    pub fn enter(&mut self) {
        self.ws.enter();
    }

    // ---- Commands ----

    pub fn undo(&mut self) {
        self.ws.undo();
    }

    pub fn redo(&mut self) {
        self.ws.redo();
    }

    pub fn delete_selection(&mut self) {
        self.ws.delete_selection();
    }

    pub fn select_all(&mut self) {
        self.ws.select_all();
    }

    pub fn escape(&mut self) {
        self.ws.escape();
    }

    /// Moves the selection by `(dx, dy)` canvas units.
    pub fn nudge(&mut self, dx: f32, dy: f32) {
        self.ws.nudge([dx, dy]);
    }

    pub fn zoom_to_fit(&mut self) {
        self.ws.zoom_to_fit();
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.ws.zoom_by(factor);
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.ws.set_zoom(zoom);
    }

    /// Runs a JSON command array as one undo step (see `animate_editor::json`).
    pub fn apply(&mut self, commands: &str, label: Option<String>) -> Result<(), JsError> {
        self.ws
            .apply_json(commands, label.as_deref())
            .map_err(js_err)
    }

    /// Starts a gesture from a panel (scrubbing a number): one undo step.
    pub fn begin_gesture(&mut self, label: &str) {
        self.ws.begin_gesture(label);
    }

    /// Replaces the panel gesture's edit with a JSON command array.
    pub fn update_gesture(&mut self, commands: &str) -> Result<(), JsError> {
        self.ws.update_gesture_json(commands).map_err(js_err)
    }

    pub fn commit_gesture(&mut self) {
        self.ws.commit_gesture();
    }

    pub fn cancel_gesture(&mut self) {
        self.ws.cancel_gesture();
    }

    // ---- Queries (JSON) ----

    pub fn take_changes(&mut self) -> String {
        self.ws.take_changes_json()
    }

    pub fn artboards(&self) -> String {
        self.ws.artboards_json()
    }

    pub fn layers(&self, artboard: &str) -> String {
        self.ws.layers_json(artboard)
    }

    pub fn node(&self, node: &str) -> String {
        self.ws.node_json(node)
    }

    pub fn selection(&self) -> String {
        self.ws.selection_json()
    }

    pub fn history(&self) -> String {
        self.ws.history_json()
    }

    pub fn view(&self) -> String {
        self.ws.view_json()
    }

    pub fn artboard_labels(&self) -> String {
        self.ws.artboard_labels_json()
    }

    /// The one selected path and its selected vertices, or `null`.
    pub fn path_selection(&self) -> String {
        self.ws.path_selection_json()
    }
}

impl EditorApp {
    /// Brings each artboard's scene up to date with its projection: a new
    /// scene after a rebuild, new paths after geometry patches.
    fn sync_scenes(&mut self) {
        let doc_artboards: Vec<ArtboardKey> =
            self.ws.editor.doc().artboards().map(|(k, _)| k).collect();
        let stale: Vec<ArtboardKey> = self
            .scenes
            .keys()
            .copied()
            .filter(|k| !doc_artboards.contains(k))
            .collect();
        for key in stale {
            let (_, scene) = self.scenes.remove(&key).expect("listed");
            scene.destroy(&mut self.gl);
        }
        for key in doc_artboards {
            let Some(projection) = self.ws.editor.projection_mut(key) else {
                continue;
            };
            let revision = projection.revision();
            let geometry = projection.take_geometry_changes();
            let template = projection.template();
            match self.scenes.get_mut(&key) {
                Some((built, scene)) if *built == revision => {
                    for id in geometry {
                        scene.replace_path(&mut self.gl, id, &template.nodes.shape[id.index()]);
                    }
                }
                _ => {
                    let scene = Scene::new(&mut self.gl, template);
                    if let Some((_, old)) = self.scenes.insert(key, (revision, scene)) {
                        old.destroy(&mut self.gl);
                    }
                }
            }
        }
    }

    fn draw(&mut self) {
        let surface = Rect::new(0.0, 0.0, self.width as f32, self.height as f32);
        let dpr = Mat2D::scale(self.pixel_ratio, self.pixel_ratio);
        let camera = dpr * self.ws.camera.matrix();
        self.gl.begin_frame(self.width, self.height);
        for (key, artboard) in self.ws.editor.doc().artboards() {
            let (Some(projection), Some((_, scene))) =
                (self.ws.editor.projection(key), self.scenes.get_mut(&key))
            else {
                continue;
            };
            let [x, y] = artboard.data.position;
            let view = camera * Mat2D::translate(x, y);
            // Off-screen artboards return early (their clip is empty).
            scene.draw_into(&mut self.gl, projection.instance(), &view, surface);
        }
        for item in self.ws.overlay() {
            let path = self.gl.create_path(&item.path);
            if let Some(color) = item.fill {
                self.gl.draw_path(path, &dpr, &solid(color, None), &[], 1.0);
            }
            if let Some((color, width)) = item.stroke {
                let stroke = StrokeStyle {
                    width,
                    cap: Default::default(),
                    join: Default::default(),
                    miter_limit: 4.0,
                };
                self.gl
                    .draw_path(path, &dpr, &solid(color, Some(stroke)), &[], 1.0);
            }
            self.gl.delete_path(path);
        }
        self.gl.end_frame();
    }
}

impl EditorApp {
    /// Replays the rulers' display lists on their canvases.
    fn draw_rulers(&self) {
        let Some(contexts) = &self.rulers else {
            return;
        };
        let (top, left) = self.ws.ruler_items();
        let ratio = f64::from(self.pixel_ratio);
        let theme = &self.ruler_theme;
        for (ctx, items) in contexts.iter().zip([top, left]) {
            let _ = ctx.set_transform(ratio, 0.0, 0.0, ratio, 0.0, 0.0);
            let canvas = ctx.canvas();
            let (w, h) = canvas.map_or((0.0, 0.0), |c| {
                (f64::from(c.width()), f64::from(c.height()))
            });
            ctx.clear_rect(0.0, 0.0, w / ratio, h / ratio);
            ctx.set_line_width(1.0);
            ctx.set_font(&theme.font);
            ctx.set_text_baseline("middle");
            for item in items {
                match item {
                    RulerItem::Rect { x, y, w, h, role } => {
                        ctx.set_fill_style_str(theme.color(role));
                        ctx.fill_rect(x.into(), y.into(), w.into(), h.into());
                    }
                    RulerItem::Line { from, to, role } => {
                        ctx.set_stroke_style_str(theme.color(role));
                        ctx.begin_path();
                        ctx.move_to(from[0].into(), from[1].into());
                        ctx.line_to(to[0].into(), to[1].into());
                        ctx.stroke();
                    }
                    RulerItem::Text {
                        at,
                        text,
                        vertical,
                        role,
                    } => {
                        ctx.set_fill_style_str(theme.color(role));
                        if vertical {
                            ctx.save();
                            let _ = ctx.translate(at[0].into(), at[1].into());
                            let _ = ctx.rotate(-std::f64::consts::FRAC_PI_2);
                            ctx.set_text_align("right");
                            let _ = ctx.fill_text(&text, 0.0, 0.0);
                            ctx.restore();
                        } else {
                            ctx.set_text_align("left");
                            let _ = ctx.fill_text(&text, at[0].into(), at[1].into());
                        }
                    }
                }
            }
        }
    }
}

fn solid(color: Rgba8, stroke: Option<StrokeStyle>) -> Paint {
    Paint {
        kind: PaintKind::Solid(color.to_color()),
        stroke,
    }
}

fn pointer(x: f32, y: f32, flags: u32) -> Pointer {
    Pointer {
        x,
        y,
        shift: flags & SHIFT != 0,
        alt: flags & ALT != 0,
        ctrl: flags & CTRL != 0,
        middle: flags & MIDDLE != 0,
    }
}

/// `None` when WebGL2 is unavailable.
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
