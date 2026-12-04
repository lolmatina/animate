use std::collections::HashMap;

use animate_core::{Alignment, Fit, Mat2D, NodeId, Paint, PaintKind, StrokeStyle, fit_transform};
use animate_editor::{
    ArtboardKey, Editor, KeyShape, Pointer, Rgba8, RulerItem, RulerRole, SnapSettings,
    TimelineItem, TimelineRole, Tool, Workspace,
};
use animate_render::{GlRenderer, Rect, Renderer, Scene};
use animate_render_canvas2d::CanvasRenderer;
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
    /// The timeline's key lanes canvas.
    timeline: Option<CanvasRenderingContext2d>,
    /// The Curves panel's canvas.
    curves: Option<CanvasRenderingContext2d>,
    timeline_theme: TimelineTheme,
    /// The Canvas2D parity preview, when shown.
    preview: Option<Preview>,
    /// Paths patched since the last frame, per artboard (for the preview).
    preview_geometry: Vec<(ArtboardKey, NodeId)>,
}

/// The active artboard drawn by the runtime's default backend, Canvas2D, on
/// a small canvas, to check parity with the WebGL2 canvas (design doc §5.1).
struct Preview {
    renderer: CanvasRenderer,
    /// The artboard and projection revision the scene was built for.
    scene: Option<(ArtboardKey, u64, Scene)>,
    /// Backing store size (device px).
    width: u32,
    height: u32,
}

/// Lanes colors by `TimelineRole` (CSS colors from the app's theme) and
/// font.
struct TimelineTheme {
    colors: Vec<String>,
    font: String,
}

impl Default for TimelineTheme {
    fn default() -> Self {
        let colors = [
            "#18181b",                // background
            "#1c1c1f",                // ruler
            "#2e2e33",                // border
            "#5c5f6a",                // tick
            "#9a9ca5",                // text
            "rgba(56,139,253,0.10)",  // row-selected
            "rgba(0,0,0,0.25)",       // past-end
            "#4b4e57",                // segment
            "#c8cad0",                // key
            "#388bfd",                // key-selected
            "#f24822",                // playhead
            "rgba(56,139,253,0.20)",  // marquee
            "#232327",                // grid
            "#c8cad0",                // curve
            "#f2545b",                // curve-x
            "#3ecf8e",                // curve-y
            "#e8e8ea",                // handle
            "rgba(255,255,255,0.05)", // flat-box
        ];
        Self {
            colors: colors.map(String::from).to_vec(),
            font: "10px sans-serif".into(),
        }
    }
}

impl TimelineTheme {
    fn color(&self, role: TimelineRole) -> &str {
        self.colors
            .get(role as usize)
            .map_or("#888", String::as_str)
    }
}

fn context_2d(canvas: &HtmlCanvasElement) -> Result<CanvasRenderingContext2d, JsError> {
    canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok())
        .ok_or_else(|| JsError::new("Canvas2D is not available"))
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
            timeline: None,
            curves: None,
            timeline_theme: TimelineTheme::default(),
            preview: None,
            preview_geometry: Vec::new(),
        })
    }

    /// Replaces the document. On error the current one stays.
    pub fn open(&mut self, json: &str) -> Result<(), JsError> {
        let editor = Editor::open(json).map_err(js_err)?;
        for (_, (_, scene)) in self.scenes.drain() {
            scene.destroy(&mut self.gl);
        }
        // Keys and revisions start over in the new document.
        if let Some(p) = &mut self.preview {
            if let Some((_, _, scene)) = p.scene.take() {
                scene.destroy(&mut p.renderer);
            }
        }
        self.preview_geometry.clear();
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

    /// Advances playback by `dt` seconds, then draws the canvas and the
    /// timeline if anything changed. Returns whether playback goes on (the
    /// host then asks for another frame).
    pub fn frame(&mut self, dt: f32) -> bool {
        let playing = self.ws.advance(dt);
        if self.ws.needs_render() && self.width > 0 && self.height > 0 {
            self.sync_scenes();
            self.draw();
            self.draw_rulers();
            self.draw_preview();
            self.ws.rendered();
        }
        // The lanes and the curves share the time view and the dirty flag.
        if self.ws.take_timeline_dirty() {
            self.draw_timeline();
            self.draw_curves();
        }
        playing
    }

    // ---- Animate mode (milestone 6) ----

    /// Enters or leaves Animate mode.
    pub fn set_animate(&mut self, on: bool) {
        self.ws.set_animate(on);
    }

    pub fn is_animate(&self) -> bool {
        self.ws.is_animate()
    }

    /// Shows an animation (Animate mode). Unknown keys are ignored.
    pub fn choose_animation(&mut self, animation: &str) {
        if let Some(key) = animate_editor::json::parse_animation_key(animation) {
            self.ws.choose_animation(key);
        }
    }

    /// Moves the playhead (seconds; lands on a frame).
    pub fn set_time(&mut self, t: f32) {
        self.ws.set_time(t);
    }

    pub fn step(&mut self, frames: i32) {
        self.ws.step(frames);
    }

    pub fn go_to_start(&mut self) {
        self.ws.go_to_start();
    }

    pub fn go_to_end(&mut self) {
        self.ws.go_to_end();
    }

    pub fn play(&mut self) {
        self.ws.play();
    }

    pub fn pause(&mut self) {
        self.ws.pause();
    }

    pub fn toggle_play(&mut self) {
        self.ws.toggle_play();
    }

    /// The playhead in seconds (read by the host every played frame).
    pub fn time(&self) -> f32 {
        self.ws.time()
    }

    pub fn is_playing(&self) -> bool {
        self.ws.is_playing()
    }

    /// Copies the selected keys; returns how many.
    pub fn copy_keys(&mut self) -> u32 {
        self.ws.copy_keys() as u32
    }

    pub fn paste_keys(&mut self) {
        self.ws.paste_keys();
    }

    /// Copies the selected layers with their tracks; returns how many.
    pub fn copy_nodes(&mut self) -> u32 {
        self.ws.copy_nodes() as u32
    }

    pub fn can_paste_nodes(&self) -> bool {
        self.ws.can_paste_nodes()
    }

    pub fn paste_nodes(&mut self) {
        self.ws.paste_nodes();
    }

    /// Ctrl/Cmd+C: the selected keys in Animate mode, else the selected
    /// layers. Returns `"keys:N"`, `"nodes:N"`, or `""` when nothing was
    /// copied.
    pub fn copy(&mut self) -> String {
        self.ws
            .copy()
            .map_or_else(String::new, |(what, n)| format!("{what}:{n}"))
    }

    /// Ctrl/Cmd+V: pastes what was copied last.
    pub fn paste(&mut self) {
        self.ws.paste();
    }

    // ---- SVG import (milestone 8) ----

    /// The import dialog's dry run: the SVG's size, layer count and report,
    /// or `{ "error": message }`. Edits nothing.
    pub fn inspect_svg(&self, bytes: &[u8], name: &str) -> String {
        self.ws.inspect_svg_json(bytes, name)
    }

    /// Imports an SVG as one undo step (see
    /// `Workspace::import_svg_json` for `options`). Returns the result with
    /// its report, or `{ "error": message }`.
    pub fn import_svg(&mut self, bytes: &[u8], name: &str, options: &str) -> String {
        self.ws.import_svg_json(bytes, name, options)
    }

    /// Shows or hides a layer's track rows.
    pub fn set_timeline_expanded(&mut self, node: &str, expanded: bool) {
        self.ws.set_timeline_expanded_json(node, expanded);
    }

    /// The key lanes canvas; its backing store is sized by the host.
    pub fn set_timeline_canvas(&mut self, canvas: &HtmlCanvasElement) -> Result<(), JsError> {
        self.timeline = Some(context_2d(canvas)?);
        self.ws.set_timeline_size(0.0, 0.0);
        Ok(())
    }

    /// The lanes canvas size in CSS px (its backing store is that times the
    /// device pixel ratio).
    pub fn set_timeline_size(&mut self, width: f32, height: f32) {
        self.ws.set_timeline_size(width, height);
    }

    /// The rows' scroll position (from the host's track list).
    pub fn set_timeline_scroll(&mut self, y: f32) {
        self.ws.set_timeline_scroll(y);
    }

    /// Lanes colors (any CSS color) in `TimelineRole` order, and the font.
    pub fn set_timeline_theme(&mut self, colors: Vec<String>, font: String) {
        self.timeline_theme = TimelineTheme { colors, font };
        self.ws.mark_timeline_dirty();
    }

    pub fn timeline_pointer_down(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.timeline_pointer_down(pointer(x, y, flags));
    }

    /// Double-click on the lanes: selects the key there and moves the
    /// playhead to it. Returns false when no key is there.
    pub fn timeline_double_click(&mut self, x: f32, y: f32, flags: u32) -> bool {
        self.ws.timeline_double_click(pointer(x, y, flags))
    }

    pub fn timeline_pointer_move(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.timeline_pointer_move(pointer(x, y, flags));
    }

    pub fn timeline_pointer_up(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.timeline_pointer_up(pointer(x, y, flags));
    }

    /// Ctrl/Cmd+wheel zooms time; otherwise `dx` pans it.
    pub fn timeline_wheel(&mut self, dx: f32, dy: f32, zoom: bool, x: f32) {
        self.ws.timeline_wheel(dx, dy, zoom, x);
    }

    /// A right-click on the lanes: selects the key under the pointer and
    /// returns whether to show the keys' menu.
    pub fn timeline_context_menu(&mut self, x: f32, y: f32, flags: u32) -> bool {
        self.ws.timeline_context_menu(pointer(x, y, flags))
    }

    pub fn timeline_cursor(&self, x: f32, y: f32) -> String {
        self.ws.timeline_cursor(x, y).name()
    }

    // ---- Curve editor (milestone 7) ----

    /// The Curves panel's canvas; its backing store is sized by the host.
    pub fn set_curves_canvas(&mut self, canvas: &HtmlCanvasElement) -> Result<(), JsError> {
        self.curves = Some(context_2d(canvas)?);
        self.ws.set_curves_size(0.0, 0.0);
        Ok(())
    }

    /// The curves canvas size in CSS px; zero while the panel is hidden
    /// (nothing is drawn then).
    pub fn set_curves_size(&mut self, width: f32, height: f32) {
        self.ws.set_curves_size(width, height);
    }

    pub fn curves_pointer_down(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.curves_pointer_down(pointer(x, y, flags));
    }

    pub fn curves_pointer_move(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.curves_pointer_move(pointer(x, y, flags));
    }

    pub fn curves_pointer_up(&mut self, x: f32, y: f32, flags: u32) {
        self.ws.curves_pointer_up(pointer(x, y, flags));
    }

    /// Ctrl/Cmd zooms time, Alt zooms values, Shift pans time; otherwise
    /// the wheel pans values.
    pub fn curves_wheel(&mut self, dx: f32, dy: f32, x: f32, y: f32, flags: u32) {
        self.ws.curves_wheel(dx, dy, pointer(x, y, flags));
    }

    /// A right-click on the curves: selects what is under the pointer and
    /// returns whether to show the keys' menu.
    pub fn curves_context_menu(&mut self, x: f32, y: f32, flags: u32) -> bool {
        self.ws.curves_context_menu(pointer(x, y, flags))
    }

    pub fn curves_cursor(&self, x: f32, y: f32) -> String {
        self.ws.curves_cursor(x, y).name()
    }

    /// Frames the shown curves' values.
    pub fn fit_curves(&mut self) {
        self.ws.fit_curves();
    }

    /// Picks a track for the curve editor (`toggle`: Shift or Ctrl/Cmd).
    pub fn select_track(&mut self, node: &str, prop: &str, toggle: bool) {
        self.ws.select_track_json(node, prop, toggle);
    }

    /// Selects every key of a track (the Curves panel's legend).
    pub fn select_curve_keys(&mut self, node: &str, prop: &str) {
        self.ws.select_curve_keys_json(node, prop);
    }

    /// The shown curves (the Curves panel's legend).
    pub fn curve_tracks(&self) -> String {
        self.ws.curve_tracks_json()
    }

    /// The selected keys' ease (the interpolation panel).
    pub fn key_ease(&self) -> String {
        self.ws.key_ease_json()
    }

    /// The selected keys' frame, value, property and layer.
    pub fn key_info(&self) -> String {
        self.ws.key_info_json()
    }

    /// Every ease preset, in menu order.
    pub fn ease_presets(&self) -> String {
        animate_editor::json::ease_presets_json()
    }

    pub fn animate_state(&self) -> String {
        self.ws.animate_json()
    }

    pub fn animations(&self, artboard: &str) -> String {
        self.ws.animations_json(artboard)
    }

    pub fn timeline_rows(&self) -> String {
        self.ws.timeline_rows_json()
    }

    pub fn selected_keys(&self) -> String {
        self.ws.selected_keys_json()
    }

    /// Shows the Canvas2D parity preview on `canvas`, or hides it (`None`).
    pub fn set_preview_canvas(&mut self, canvas: Option<HtmlCanvasElement>) -> Result<(), JsError> {
        if let Some(mut old) = self.preview.take() {
            if let Some((_, _, scene)) = old.scene.take() {
                scene.destroy(&mut old.renderer);
            }
        }
        if let Some(canvas) = canvas {
            let renderer = CanvasRenderer::new(context_2d(&canvas)?).map_err(|e| js_err(&e))?;
            self.preview = Some(Preview {
                renderer,
                scene: None,
                width: canvas.width(),
                height: canvas.height(),
            });
        }
        self.preview_geometry.clear();
        self.ws.mark_view_changed();
        Ok(())
    }

    /// The preview canvas's backing store size (device px), set by the host.
    pub fn set_preview_size(&mut self, width: u32, height: u32) {
        if let Some(p) = &mut self.preview {
            p.width = width;
            p.height = height;
            self.ws.mark_view_changed();
        }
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
        self.rulers = Some([context_2d(top)?, context_2d(left)?]);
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
            if self.preview.is_some() {
                self.preview_geometry
                    .extend(geometry.iter().map(|&id| (key, id)));
            }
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

impl EditorApp {
    /// Draws the active artboard into the parity preview (contain fit, as
    /// the runtime's default), from the same instance as the GL canvas.
    fn draw_preview(&mut self) {
        let geometry = std::mem::take(&mut self.preview_geometry);
        let Some(preview) = &mut self.preview else {
            return;
        };
        let doc = self.ws.editor.doc();
        let Some(artboard) = doc
            .meta
            .active_artboard
            .filter(|&a| doc.artboard(a).is_some_and(|a| a.attached))
            .or_else(|| doc.artboards().next().map(|(k, _)| k))
        else {
            return;
        };
        let Some(projection) = self.ws.editor.projection(artboard) else {
            return;
        };
        let template = projection.template();
        let revision = projection.revision();
        match &mut preview.scene {
            Some((key, built, scene)) if *key == artboard && *built == revision => {
                for (_, id) in geometry.iter().filter(|(k, _)| *k == artboard) {
                    scene.replace_path(
                        &mut preview.renderer,
                        *id,
                        &template.nodes.shape[id.index()],
                    );
                }
            }
            _ => {
                let scene = Scene::new(&mut preview.renderer, template);
                if let Some((_, _, old)) = preview.scene.replace((artboard, revision, scene)) {
                    old.destroy(&mut preview.renderer);
                }
            }
        }
        if preview.width == 0 || preview.height == 0 {
            return;
        }
        let view = fit_transform(
            Fit::Contain,
            Alignment::CENTER,
            [template.width, template.height],
            [preview.width as f32, preview.height as f32],
            self.pixel_ratio,
        );
        let (_, _, scene) = preview.scene.as_mut().expect("built above");
        scene.draw(
            &mut preview.renderer,
            projection.instance(),
            &view,
            preview.width,
            preview.height,
        );
    }

    /// Replays the timeline lanes' display list on its canvas.
    fn draw_timeline(&mut self) {
        if self.timeline.is_none() {
            return;
        }
        let items = self.ws.timeline_items();
        if let Some(ctx) = &self.timeline {
            replay(ctx, items, &self.timeline_theme, self.pixel_ratio);
        }
    }

    /// Replays the curve editor's display list on its canvas (not while
    /// the Curves panel is hidden).
    fn draw_curves(&mut self) {
        if self.curves.is_none() || self.ws.curves_size()[1] <= 0.0 {
            return;
        }
        let items = self.ws.curves_items();
        if let Some(ctx) = &self.curves {
            replay(ctx, items, &self.timeline_theme, self.pixel_ratio);
        }
    }
}

/// Dashed strokes: 3 px on, 3 px off, as short strokes (no `js-sys` for
/// `setLineDash`).
fn dashes(ctx: &CanvasRenderingContext2d, points: &[[f64; 2]]) {
    let mut phase = 0.0;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length <= 0.0 {
            continue;
        }
        let dir = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let mut s = 0.0;
        while s < length {
            let on = (phase + s) % 6.0;
            let e = if on < 3.0 {
                (s + 3.0 - on).min(length)
            } else {
                (s + 6.0 - on).min(length)
            };
            if on < 3.0 {
                ctx.move_to(a[0] + dir[0] * s, a[1] + dir[1] * s);
                ctx.line_to(a[0] + dir[0] * e, a[1] + dir[1] * e);
            }
            s = e;
        }
        phase = (phase + length) % 6.0;
    }
}

/// Replays a timeline or curves display list on a Canvas2D context.
fn replay(
    ctx: &CanvasRenderingContext2d,
    items: Vec<TimelineItem>,
    theme: &TimelineTheme,
    pixel_ratio: f32,
) {
    {
        let ratio = f64::from(pixel_ratio);
        let _ = ctx.set_transform(ratio, 0.0, 0.0, ratio, 0.0, 0.0);
        if let Some(c) = ctx.canvas() {
            ctx.clear_rect(
                0.0,
                0.0,
                f64::from(c.width()) / ratio,
                f64::from(c.height()) / ratio,
            );
        }
        ctx.set_line_width(1.0);
        ctx.set_font(&theme.font);
        ctx.set_text_baseline("middle");
        ctx.set_text_align("left");
        for item in items {
            match item {
                TimelineItem::Rect { x, y, w, h, role } => {
                    ctx.set_fill_style_str(theme.color(role));
                    ctx.fill_rect(x.into(), y.into(), w.into(), h.into());
                    if role == TimelineRole::Marquee {
                        ctx.set_stroke_style_str(theme.color(TimelineRole::KeySelected));
                        ctx.stroke_rect(
                            f64::from(x.round()) + 0.5,
                            f64::from(y.round()) + 0.5,
                            w.into(),
                            h.into(),
                        );
                    }
                }
                TimelineItem::Line {
                    from,
                    to,
                    dashed,
                    role,
                } => {
                    ctx.set_stroke_style_str(theme.color(role));
                    ctx.begin_path();
                    let (a, b) = (
                        [f64::from(from[0]), f64::from(from[1])],
                        [f64::from(to[0]), f64::from(to[1])],
                    );
                    if dashed {
                        dashes(ctx, &[a, b]);
                    } else {
                        ctx.move_to(a[0], a[1]);
                        ctx.line_to(b[0], b[1]);
                    }
                    ctx.stroke();
                }
                TimelineItem::Text { at, text, role } => {
                    ctx.set_fill_style_str(theme.color(role));
                    let _ = ctx.fill_text(&text, at[0].into(), at[1].into());
                }
                TimelineItem::Key {
                    at,
                    shape,
                    size,
                    role,
                } => {
                    let (x, y, s) = (f64::from(at[0]), f64::from(at[1]), f64::from(size));
                    ctx.begin_path();
                    match shape {
                        KeyShape::Diamond => {
                            ctx.move_to(x, y - s);
                            ctx.line_to(x + s, y);
                            ctx.line_to(x, y + s);
                            ctx.line_to(x - s, y);
                            ctx.close_path();
                        }
                        KeyShape::Square => {
                            let h = s * 0.8;
                            ctx.rect(x - h, y - h, 2.0 * h, 2.0 * h);
                        }
                        KeyShape::Circle => {
                            let _ = ctx.arc(x, y, s * 0.85, 0.0, std::f64::consts::TAU);
                        }
                    }
                    ctx.set_fill_style_str(theme.color(role));
                    ctx.fill();
                    ctx.set_stroke_style_str(theme.color(TimelineRole::Background));
                    ctx.stroke();
                }
                TimelineItem::Curve {
                    from,
                    c1,
                    c2,
                    to,
                    dashed,
                    width,
                    role,
                } => {
                    let p = |v: [f32; 2]| [f64::from(v[0]), f64::from(v[1])];
                    let (a, b, c, d) = (p(from), p(c1), p(c2), p(to));
                    ctx.set_stroke_style_str(theme.color(role));
                    ctx.set_line_width(width.into());
                    ctx.begin_path();
                    let straight = b == a && c == d;
                    if dashed {
                        let points: Vec<[f64; 2]> = if straight {
                            vec![a, d]
                        } else {
                            (0..=24)
                                .map(|i| {
                                    let s = f64::from(i) / 24.0;
                                    let r = 1.0 - s;
                                    let (k0, k1, k2, k3) =
                                        (r * r * r, 3.0 * r * r * s, 3.0 * r * s * s, s * s * s);
                                    [
                                        k0 * a[0] + k1 * b[0] + k2 * c[0] + k3 * d[0],
                                        k0 * a[1] + k1 * b[1] + k2 * c[1] + k3 * d[1],
                                    ]
                                })
                                .collect()
                        };
                        dashes(ctx, &points);
                    } else {
                        ctx.move_to(a[0], a[1]);
                        if straight {
                            ctx.line_to(d[0], d[1]);
                        } else {
                            ctx.bezier_curve_to(b[0], b[1], c[0], c[1], d[0], d[1]);
                        }
                    }
                    ctx.stroke();
                    ctx.set_line_width(1.0);
                }
                TimelineItem::Handle { at, role } => {
                    ctx.begin_path();
                    let _ = ctx.arc(at[0].into(), at[1].into(), 3.5, 0.0, std::f64::consts::TAU);
                    ctx.set_fill_style_str(theme.color(TimelineRole::Background));
                    ctx.fill();
                    ctx.set_stroke_style_str(theme.color(role));
                    ctx.stroke();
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
