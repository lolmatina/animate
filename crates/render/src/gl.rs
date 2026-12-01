//! WebGL2 / OpenGL ES 3.0 backend built on `glow`.

use animate_core::{Color, Mat2D};
use glow::HasContext;

use crate::Renderer;

const VERTEX_SHADER: &str = r#"#version 300 es
in vec2 a_pos;
uniform mat3 u_matrix;
uniform vec2 u_resolution;
void main() {
    vec2 p = (u_matrix * vec3(a_pos, 1.0)).xy;
    vec2 clip = p / u_resolution * 2.0 - 1.0;
    gl_Position = vec4(clip.x, -clip.y, 0.0, 1.0);
}
"#;

const FRAGMENT_SHADER: &str = r#"#version 300 es
precision mediump float;
uniform vec4 u_color;
out vec4 o_color;
void main() {
    // Premultiplied alpha output.
    o_color = vec4(u_color.rgb * u_color.a, u_color.a);
}
"#;

/// Unit quad as a triangle strip: (0,0) (1,0) (0,1) (1,1).
const UNIT_QUAD: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];

pub struct GlRenderer {
    gl: glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    u_matrix: Option<glow::UniformLocation>,
    u_color: Option<glow::UniformLocation>,
    u_resolution: Option<glow::UniformLocation>,
}

impl GlRenderer {
    pub fn new(gl: glow::Context) -> Result<Self, String> {
        // SAFETY: all calls use objects created on this same context, and the
        // context is owned by the renderer for its whole lifetime.
        unsafe {
            let program = link_program(&gl, VERTEX_SHADER, FRAGMENT_SHADER)?;

            let vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(vao));

            let vbo = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let bytes: Vec<u8> = UNIT_QUAD.iter().flat_map(|v| v.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);

            let a_pos = gl
                .get_attrib_location(program, "a_pos")
                .ok_or("missing attribute a_pos")?;
            gl.enable_vertex_attrib_array(a_pos);
            gl.vertex_attrib_pointer_f32(a_pos, 2, glow::FLOAT, false, 0, 0);
            gl.bind_vertex_array(None);

            let u_matrix = gl.get_uniform_location(program, "u_matrix");
            let u_color = gl.get_uniform_location(program, "u_color");
            let u_resolution = gl.get_uniform_location(program, "u_resolution");

            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);

            Ok(Self {
                gl,
                program,
                vao,
                vbo,
                u_matrix,
                u_color,
                u_resolution,
            })
        }
    }
}

impl Renderer for GlRenderer {
    fn begin_frame(&mut self, width: u32, height: u32, clear: Color) {
        let gl = &self.gl;
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            gl.viewport(0, 0, width as i32, height as i32);
            gl.clear_color(
                clear.r * clear.a,
                clear.g * clear.a,
                clear.b * clear.a,
                clear.a,
            );
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.use_program(Some(self.program));
            gl.uniform_2_f32(self.u_resolution.as_ref(), width as f32, height as f32);
            gl.bind_vertex_array(Some(self.vao));
        }
    }

    fn fill_rect(&mut self, transform: Mat2D, width: f32, height: f32, color: Color) {
        let matrix = (transform * Mat2D::scale(width, height)).to_mat3();
        let gl = &self.gl;
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            gl.uniform_matrix_3_f32_slice(self.u_matrix.as_ref(), false, &matrix);
            gl.uniform_4_f32(self.u_color.as_ref(), color.r, color.g, color.b, color.a);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    fn end_frame(&mut self) {
        // SAFETY: see `GlRenderer::new`.
        unsafe { self.gl.bind_vertex_array(None) };
    }
}

impl Drop for GlRenderer {
    fn drop(&mut self) {
        // SAFETY: see `GlRenderer::new`.
        unsafe {
            self.gl.delete_buffer(self.vbo);
            self.gl.delete_vertex_array(self.vao);
            self.gl.delete_program(self.program);
        }
    }
}

/// # Safety
/// `gl` must be a valid, current context.
unsafe fn link_program(gl: &glow::Context, vs: &str, fs: &str) -> Result<glow::Program, String> {
    // SAFETY: forwarded from the caller.
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::with_capacity(2);
        for (kind, source) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                let log = gl.get_shader_info_log(shader);
                gl.delete_shader(shader);
                return Err(format!("shader compile failed: {log}"));
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.link_program(program);
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(format!("program link failed: {log}"));
        }
        Ok(program)
    }
}
