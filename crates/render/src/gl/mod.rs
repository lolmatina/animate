//! WebGL2 / OpenGL ES 3.0 backend built on `glow`.
//!
//! - Paths are tessellated with `lyon` on first use and cached per path. The
//!   tolerance follows the on-screen scale, and a mesh is rebuilt when the path
//!   is drawn more than twice as large as it was tessellated for.
//! - The 8-bit stencil holds the clip depth in bits 0–6 and a stroke mark in
//!   bit 7. Every draw only touches samples whose clip depth equals the
//!   current one.
//! - Clips: `push_clip` increments the depth inside the clip path's fill;
//!   `pop_clip` resets every sample above the outer depth within the clip's
//!   bounding box.
//! - Strokes blend once where their triangles overlap, like Canvas2D: the
//!   color pass only draws on unmarked samples and marks them, and a second,
//!   color-less pass over the same mesh clears the marks.
//! - Layers draw into pooled multisampled surfaces (each with its own
//!   stencil, so clips inside a layer start at depth 0), resolved with a blit
//!   and composited as a textured quad, clipped like any draw.

mod ramp;
mod shaders;
mod surface;

use animate_core::{GradientStop, Mat2D, Paint, PaintKind, StrokeStyle};
use animate_geometry::{Mesh, PathData, Rect, fill_mesh, stroke_mesh};
use glow::HasContext;

use crate::{PathId, Renderer, scene::premultiply};
use ramp::RampCache;
use shaders::{COMPOSITE_FS, COMPOSITE_VS, PATH_FS, PATH_VS, POSITION, link_program};
use surface::Surface;

/// Maximum distance, in device pixels, between a curve and its flattening.
const TOLERANCE_PX: f32 = 0.25;
/// Most anti-aliasing samples requested for layer surfaces.
const MAX_SAMPLES: i32 = 4;

/// Unit quad as a triangle strip: (0,0) (1,0) (0,1) (1,1).
const UNIT_QUAD: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// Stencil bits holding the clip depth.
const CLIP_BITS: u32 = 0x7F;
/// Stencil bit marking samples the current stroke has drawn.
const STROKE_BIT: u32 = 0x80;
/// Deepest clip nesting per target. Deeper clips are ignored.
const MAX_CLIP_DEPTH: u8 = 127;

pub struct GlRenderer {
    gl: glow::Context,
    path_program: PathProgram,
    composite_program: CompositeProgram,
    quad: GpuMesh,
    paths: Vec<Option<GlPath>>,
    free_paths: Vec<u32>,
    ramps: RampCache,
    surfaces: Vec<Surface>,
    layers: Vec<Layer>,
    samples: i32,
    /// Open clips, innermost last.
    clips: Vec<Clip>,
    /// Current clip depth of each target: the canvas, then each offscreen
    /// layer surface in use.
    clip_depths: Vec<u8>,
    width: u32,
    height: u32,
    frame: u64,
}

struct Clip {
    /// Device-pixel bounding box of the clip path, whole pixels, inside the
    /// surface. Empty when the path fills nothing.
    bounds: Rect,
    /// False when the clip was too deep and is ignored.
    applied: bool,
}

struct PathProgram {
    program: glow::Program,
    u_matrix: Option<glow::UniformLocation>,
    u_resolution: Option<glow::UniformLocation>,
    u_kind: Option<glow::UniformLocation>,
    u_color: Option<glow::UniformLocation>,
    u_gradient: Option<glow::UniformLocation>,
    u_opacity: Option<glow::UniformLocation>,
}

struct CompositeProgram {
    program: glow::Program,
    u_rect: Option<glow::UniformLocation>,
    u_resolution: Option<glow::UniformLocation>,
    u_opacity: Option<glow::UniformLocation>,
}

struct GlPath {
    data: PathData,
    fill: Option<CachedMesh>,
    strokes: Vec<CachedStroke>,
}

struct CachedMesh {
    mesh: GpuMesh,
    /// Tolerance in local units the mesh was built with.
    tolerance: f32,
}

struct CachedStroke {
    style: StrokeStyle,
    mesh: Option<CachedMesh>,
    /// Last frame this entry was drawn in.
    frame: u64,
}

#[derive(Clone, Copy)]
struct GpuMesh {
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    count: i32,
}

struct Layer {
    bounds: Rect,
    opacity: f32,
    /// False when no surface could be created; drawing then goes straight to
    /// the parent target and the opacity is lost.
    offscreen: bool,
}

impl GlRenderer {
    pub fn new(gl: glow::Context) -> Result<Self, String> {
        // SAFETY: all calls use objects created on this same context, and the
        // context is owned by the renderer for its whole lifetime.
        unsafe {
            let program = link_program(&gl, PATH_VS, PATH_FS)?;
            let uniform = |name| gl.get_uniform_location(program, name);
            let path_program = PathProgram {
                program,
                u_matrix: uniform("u_matrix"),
                u_resolution: uniform("u_resolution"),
                u_kind: uniform("u_kind"),
                u_color: uniform("u_color"),
                u_gradient: uniform("u_gradient"),
                u_opacity: uniform("u_opacity"),
            };
            gl.use_program(Some(program));
            gl.uniform_1_i32(gl.get_uniform_location(program, "u_ramp").as_ref(), 0);

            let program = link_program(&gl, COMPOSITE_VS, COMPOSITE_FS)?;
            let uniform = |name| gl.get_uniform_location(program, name);
            let composite_program = CompositeProgram {
                program,
                u_rect: uniform("u_rect"),
                u_resolution: uniform("u_resolution"),
                u_opacity: uniform("u_opacity"),
            };
            gl.use_program(Some(program));
            gl.uniform_1_i32(gl.get_uniform_location(program, "u_texture").as_ref(), 0);

            let quad = upload(
                &gl,
                None,
                &UNIT_QUAD
                    .chunks(2)
                    .map(|c| [c[0], c[1]])
                    .collect::<Vec<_>>(),
                &[],
            )?;
            let samples = gl
                .get_parameter_i32(glow::MAX_SAMPLES)
                .clamp(0, MAX_SAMPLES);

            Ok(Self {
                gl,
                path_program,
                composite_program,
                quad,
                paths: Vec::new(),
                free_paths: Vec::new(),
                ramps: RampCache::new(),
                surfaces: Vec::new(),
                layers: Vec::new(),
                samples,
                clips: Vec::new(),
                clip_depths: vec![0],
                width: 1,
                height: 1,
                frame: 0,
            })
        }
    }

    /// The framebuffer drawing currently goes to (`None` is the canvas).
    fn current_target(&self) -> Option<glow::Framebuffer> {
        let depth = self.layers.iter().filter(|l| l.offscreen).count();
        depth.checked_sub(1).map(|d| self.surfaces[d].msaa)
    }

    /// Binds the current target and clips drawing to the innermost layer.
    ///
    /// # Safety
    /// The context must be current.
    unsafe fn bind_target(&self) {
        let gl = &self.gl;
        // SAFETY: forwarded from the caller.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, self.current_target());
            match self.layers.last() {
                Some(layer) => {
                    gl.enable(glow::SCISSOR_TEST);
                    self.scissor(layer.bounds);
                }
                None => gl.disable(glow::SCISSOR_TEST),
            }
        }
    }

    /// # Safety
    /// The context must be current.
    unsafe fn scissor(&self, bounds: Rect) {
        // GL's origin is the bottom-left corner.
        let y = self.height as f32 - bounds.max[1];
        // SAFETY: forwarded from the caller.
        unsafe {
            self.gl.scissor(
                bounds.min[0] as i32,
                y as i32,
                bounds.width() as i32,
                bounds.height() as i32,
            );
        }
    }

    /// Clip depth of the current target.
    fn clip_depth(&self) -> u8 {
        *self.clip_depths.last().unwrap_or(&0)
    }

    /// Limits drawing to samples at the current clip depth, without changing
    /// the stencil.
    ///
    /// # Safety
    /// The context must be current.
    unsafe fn stencil_clip_only(&self) {
        let gl = &self.gl;
        // SAFETY: forwarded from the caller.
        unsafe {
            gl.enable(glow::STENCIL_TEST);
            gl.stencil_mask(0);
            gl.stencil_func(glow::EQUAL, i32::from(self.clip_depth()), CLIP_BITS);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
        }
    }

    /// Sets the path program's matrix and resolution uniforms.
    ///
    /// # Safety
    /// The context must be current and the path program in use.
    unsafe fn set_matrix(&self, transform: &Mat2D) {
        let gl = &self.gl;
        let p = &self.path_program;
        // SAFETY: forwarded from the caller.
        unsafe {
            gl.uniform_matrix_3_f32_slice(p.u_matrix.as_ref(), false, &transform.to_mat3());
            gl.uniform_2_f32(
                p.u_resolution.as_ref(),
                self.width as f32,
                self.height as f32,
            );
        }
    }

    /// Returns the mesh for drawing `paint` with `path` at `tolerance`,
    /// tessellating it first if there is no fine enough cached mesh.
    ///
    /// # Safety
    /// The context must be current.
    unsafe fn mesh(&mut self, path: PathId, paint: &Paint, tolerance: f32) -> Option<GpuMesh> {
        let gl = &self.gl;
        let frame = self.frame;
        let path = self.paths.get_mut(path.0 as usize)?.as_mut()?;
        let fine_enough = |cached: &&CachedMesh| cached.tolerance <= tolerance * 2.0;

        let (slot, mesh): (&mut Option<CachedMesh>, Mesh) = match paint.stroke {
            None => {
                if let Some(cached) = path.fill.as_ref().filter(fine_enough) {
                    return Some(cached.mesh);
                }
                (&mut path.fill, fill_mesh(&path.data, tolerance))
            }
            Some(style) => {
                // The entry for this style, else one no stroke used this frame
                // (an animated width), else a new one.
                let index = path
                    .strokes
                    .iter()
                    .position(|s| s.style == style)
                    .or_else(|| path.strokes.iter().position(|s| s.frame < frame))
                    .unwrap_or_else(|| {
                        path.strokes.push(CachedStroke {
                            style,
                            mesh: None,
                            frame,
                        });
                        path.strokes.len() - 1
                    });
                let entry = &mut path.strokes[index];
                entry.frame = frame;
                if entry.style == style {
                    if let Some(cached) = entry.mesh.as_ref().filter(fine_enough) {
                        return Some(cached.mesh);
                    }
                }
                entry.style = style;
                (&mut entry.mesh, stroke_mesh(&path.data, &style, tolerance))
            }
        };
        let existing = slot.as_ref().map(|c| c.mesh);
        // SAFETY: forwarded from the caller.
        let uploaded = unsafe { upload(gl, existing, &mesh.vertices, &mesh.indices).ok()? };
        *slot = Some(CachedMesh {
            mesh: uploaded,
            tolerance,
        });
        Some(uploaded)
    }

    /// # Safety
    /// The context must be current.
    unsafe fn set_paint(&mut self, paint: &Paint, stops: &[GradientStop], opacity: f32) -> bool {
        let gl = &self.gl;
        let p = &self.path_program;
        // SAFETY: forwarded from the caller.
        unsafe {
            match paint.kind {
                PaintKind::Solid(color) => {
                    let c = premultiply(color, opacity);
                    if c[3] <= 0.0 {
                        return false;
                    }
                    gl.uniform_1_i32(p.u_kind.as_ref(), 0);
                    gl.uniform_4_f32(p.u_color.as_ref(), c[0], c[1], c[2], c[3]);
                }
                PaintKind::Linear { start, end, .. } => {
                    gl.uniform_1_i32(p.u_kind.as_ref(), 1);
                    gl.uniform_4_f32(p.u_gradient.as_ref(), start[0], start[1], end[0], end[1]);
                }
                PaintKind::Radial { center, radius, .. } => {
                    gl.uniform_1_i32(p.u_kind.as_ref(), 2);
                    gl.uniform_4_f32(p.u_gradient.as_ref(), center[0], center[1], radius, 0.0);
                }
            }
            if !matches!(paint.kind, PaintKind::Solid(_)) {
                let Some(texture) = self.ramps.texture(gl, stops, self.frame) else {
                    return false;
                };
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.uniform_1_f32(p.u_opacity.as_ref(), opacity);
            }
        }
        true
    }
}

impl Renderer for GlRenderer {
    fn create_path(&mut self, data: &PathData) -> PathId {
        let path = GlPath {
            data: data.clone(),
            fill: None,
            strokes: Vec::new(),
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
        let Some(gl_path) = self.paths.get_mut(path.0 as usize).and_then(Option::take) else {
            return;
        };
        let meshes = gl_path
            .fill
            .iter()
            .chain(gl_path.strokes.iter().filter_map(|s| s.mesh.as_ref()));
        for cached in meshes {
            // SAFETY: see `GlRenderer::new`.
            unsafe { delete_mesh(&self.gl, cached.mesh) };
        }
        self.free_paths.push(path.0);
    }

    fn begin_frame(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.frame += 1;
        self.layers.clear();
        self.clips.clear();
        self.clip_depths.clear();
        self.clip_depths.push(0);
        let gl = &self.gl;
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, self.width as i32, self.height as i32);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::STENCIL_TEST);
            gl.stencil_mask(0xFF);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear_stencil(0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }

    fn draw_path(
        &mut self,
        path: PathId,
        transform: &Mat2D,
        paint: &Paint,
        stops: &[GradientStop],
        opacity: f32,
    ) {
        if opacity <= 0.0 {
            return;
        }
        let Some(tolerance) = tolerance(transform) else {
            return;
        };
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            let Some(mesh) = self.mesh(path, paint, tolerance) else {
                return;
            };
            if mesh.count == 0 {
                return;
            }
            self.gl.use_program(Some(self.path_program.program));
            if !self.set_paint(paint, stops, opacity) {
                return;
            }
            self.set_matrix(transform);
            let depth = i32::from(self.clip_depth());
            let gl = &self.gl;
            gl.bind_vertex_array(Some(mesh.vao));
            if paint.stroke.is_none() {
                self.stencil_clip_only();
                gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, 0);
                return;
            }
            // Color pass: unmarked samples at the clip depth; marks them, so
            // overlapping triangles of this stroke draw once.
            gl.enable(glow::STENCIL_TEST);
            gl.stencil_mask(STROKE_BIT);
            gl.stencil_func(glow::EQUAL, depth, CLIP_BITS | STROKE_BIT);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::INVERT);
            gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, 0);
            // Clearing pass: the same mesh unmarks exactly what was marked.
            gl.color_mask(false, false, false, false);
            gl.stencil_func(glow::EQUAL, STROKE_BIT as i32, STROKE_BIT);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::ZERO);
            gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, 0);
            gl.color_mask(true, true, true, true);
        }
    }

    fn push_layer(&mut self, bounds: Rect, opacity: f32) {
        let depth = self.layers.iter().filter(|l| l.offscreen).count();
        let (width, height, samples) = (self.width, self.height, self.samples);
        let gl = &self.gl;
        // SAFETY: see `GlRenderer::new`.
        let offscreen = unsafe {
            match self.surfaces.get(depth) {
                Some(s) if s.width == width && s.height == height => true,
                existing => {
                    if let Some(old) = existing {
                        old.delete(gl);
                    }
                    match Surface::new(gl, width, height, samples) {
                        Ok(surface) if depth < self.surfaces.len() => {
                            self.surfaces[depth] = surface;
                            true
                        }
                        Ok(surface) => {
                            self.surfaces.push(surface);
                            true
                        }
                        Err(_) => {
                            if depth < self.surfaces.len() {
                                self.surfaces.truncate(depth);
                            }
                            false
                        }
                    }
                }
            }
        };
        self.layers.push(Layer {
            bounds,
            opacity,
            offscreen,
        });
        if offscreen {
            self.clip_depths.push(0);
        }
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            self.bind_target();
            if offscreen {
                let gl = &self.gl;
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear_stencil(0);
                // Clearing respects the stencil write mask.
                gl.stencil_mask(0xFF);
                gl.clear(glow::COLOR_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
            }
        }
    }

    fn pop_layer(&mut self) {
        let Some(layer) = self.layers.pop() else {
            return;
        };
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            if !layer.offscreen {
                self.bind_target();
                return;
            }
            self.clip_depths.pop();
            let depth = self.layers.iter().filter(|l| l.offscreen).count();
            let surface = &self.surfaces[depth];
            let gl = &self.gl;
            let b = layer.bounds;
            let (x0, x1) = (b.min[0] as i32, b.max[0] as i32);
            let (y0, y1) = (
                self.height as i32 - b.max[1] as i32,
                self.height as i32 - b.min[1] as i32,
            );
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(surface.msaa));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(surface.resolve));
            gl.blit_framebuffer(
                x0,
                y0,
                x1,
                y1,
                x0,
                y0,
                x1,
                y1,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            let texture = surface.texture;

            self.bind_target();
            self.stencil_clip_only();
            let gl = &self.gl;
            let c = &self.composite_program;
            gl.use_program(Some(c.program));
            gl.uniform_4_f32(c.u_rect.as_ref(), b.min[0], b.min[1], b.max[0], b.max[1]);
            gl.uniform_2_f32(
                c.u_resolution.as_ref(),
                self.width as f32,
                self.height as f32,
            );
            gl.uniform_1_f32(c.u_opacity.as_ref(), layer.opacity);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.bind_vertex_array(Some(self.quad.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    fn push_clip(&mut self, path: PathId, transform: &Mat2D) {
        let depth = self.clip_depth();
        if depth >= MAX_CLIP_DEPTH {
            self.clips.push(Clip {
                bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
                applied: false,
            });
            return;
        }
        let surface = Rect::new(0.0, 0.0, self.width as f32, self.height as f32);
        let fill = Paint {
            kind: PaintKind::Solid(animate_core::Color::TRANSPARENT),
            stroke: None,
        };
        // A path that fills nothing (or cannot be drawn) still raises the
        // depth, so everything inside the clip is hidden.
        let mut bounds = Rect::new(0.0, 0.0, 0.0, 0.0);
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            let mesh = tolerance(transform).and_then(|t| self.mesh(path, &fill, t));
            if let Some(mesh) = mesh.filter(|m| m.count > 0) {
                if let Some(local) = self
                    .paths
                    .get(path.0 as usize)
                    .and_then(Option::as_ref)
                    .and_then(|p| p.data.bounds())
                {
                    bounds = local.transform(transform).round_out().intersect(&surface);
                }
                let gl = &self.gl;
                gl.use_program(Some(self.path_program.program));
                self.set_matrix(transform);
                gl.color_mask(false, false, false, false);
                gl.enable(glow::STENCIL_TEST);
                gl.stencil_mask(CLIP_BITS);
                gl.stencil_func(glow::EQUAL, i32::from(depth), CLIP_BITS);
                gl.stencil_op(glow::KEEP, glow::KEEP, glow::INCR);
                gl.bind_vertex_array(Some(mesh.vao));
                gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, 0);
                gl.color_mask(true, true, true, true);
            }
        }
        if let Some(d) = self.clip_depths.last_mut() {
            *d = depth + 1;
        }
        self.clips.push(Clip {
            bounds,
            applied: true,
        });
    }

    fn pop_clip(&mut self) {
        let Some(clip) = self.clips.pop() else {
            return;
        };
        if !clip.applied {
            return;
        }
        let depth = self.clip_depth().saturating_sub(1);
        if let Some(d) = self.clip_depths.last_mut() {
            *d = depth;
        }
        let b = clip.bounds;
        if b.is_empty() {
            return;
        }
        // Every sample above `depth` lies inside the clip's bounding box:
        // reset them with one quad instead of drawing the path again.
        let quad = Mat2D {
            a: b.width(),
            b: 0.0,
            c: 0.0,
            d: b.height(),
            e: b.min[0],
            f: b.min[1],
        };
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            let gl = &self.gl;
            gl.use_program(Some(self.path_program.program));
            self.set_matrix(&quad);
            gl.color_mask(false, false, false, false);
            gl.enable(glow::STENCIL_TEST);
            gl.stencil_mask(CLIP_BITS);
            // Passes where `depth < stencil depth`, writing `depth`.
            gl.stencil_func(glow::LESS, i32::from(depth), CLIP_BITS);
            gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
            gl.bind_vertex_array(Some(self.quad.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.color_mask(true, true, true, true);
        }
    }

    fn end_frame(&mut self) {
        // SAFETY: see `GlRenderer::new`.
        unsafe { self.gl.bind_vertex_array(None) };
    }
}

/// Tessellation tolerance in local units for drawing with `transform`, or
/// `None` when the transform collapses the path or is not finite.
fn tolerance(transform: &Mat2D) -> Option<f32> {
    let scale = (transform.a * transform.d - transform.b * transform.c)
        .abs()
        .sqrt();
    (scale > 0.0 && scale.is_finite()).then(|| (TOLERANCE_PX / scale).clamp(1e-4, 1e4))
}

impl Drop for GlRenderer {
    fn drop(&mut self) {
        let ids: Vec<u32> = (0..self.paths.len() as u32).collect();
        for id in ids {
            self.delete_path(PathId(id));
        }
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            let gl = &self.gl;
            self.ramps.delete_all(gl);
            for surface in &self.surfaces {
                surface.delete(gl);
            }
            delete_mesh(gl, self.quad);
            gl.delete_program(self.path_program.program);
            gl.delete_program(self.composite_program.program);
        }
    }
}

/// Uploads vertices (and indices, if any) into `existing` buffers or new ones.
///
/// # Safety
/// `gl` must be a valid, current context; `existing` must belong to it.
unsafe fn upload(
    gl: &glow::Context,
    existing: Option<GpuMesh>,
    vertices: &[[f32; 2]],
    indices: &[u32],
) -> Result<GpuMesh, String> {
    // SAFETY: forwarded from the caller.
    unsafe {
        let mesh = match existing {
            Some(mesh) => mesh,
            None => {
                let vao = gl.create_vertex_array()?;
                let vertices = gl.create_buffer()?;
                let indices = gl.create_buffer()?;
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
                gl.enable_vertex_attrib_array(POSITION);
                gl.vertex_attrib_pointer_f32(POSITION, 2, glow::FLOAT, false, 0, 0);
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
                GpuMesh {
                    vao,
                    vertices,
                    indices,
                    count: 0,
                }
            }
        };
        gl.bind_vertex_array(Some(mesh.vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(mesh.vertices));
        gl.buffer_data_u8_slice(
            glow::ARRAY_BUFFER,
            as_bytes(vertices.as_flattened()),
            glow::STATIC_DRAW,
        );
        gl.buffer_data_u8_slice(
            glow::ELEMENT_ARRAY_BUFFER,
            as_bytes(indices),
            glow::STATIC_DRAW,
        );
        gl.bind_vertex_array(None);
        Ok(GpuMesh {
            count: indices.len() as i32,
            ..mesh
        })
    }
}

/// # Safety
/// `gl` must be the valid, current context `mesh` belongs to.
unsafe fn delete_mesh(gl: &glow::Context, mesh: GpuMesh) {
    // SAFETY: forwarded from the caller.
    unsafe {
        gl.delete_vertex_array(mesh.vao);
        gl.delete_buffer(mesh.vertices);
        gl.delete_buffer(mesh.indices);
    }
}

/// Number types that can be uploaded byte for byte.
trait Pod: Copy {}
impl Pod for f32 {}
impl Pod for u32 {}

/// Views plain numbers as bytes for upload.
fn as_bytes<T: Pod>(values: &[T]) -> &[u8] {
    // SAFETY: `Pod` types (f32, u32) have no padding and any byte is a valid
    // u8; the length covers exactly the slice's memory, which outlives the
    // returned borrow.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}
