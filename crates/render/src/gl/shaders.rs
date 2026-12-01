use glow::HasContext;

/// Every program reads its vertex positions from attribute 0, so all meshes
/// share one vertex layout.
pub(super) const POSITION: u32 = 0;

/// Maps local coordinates to clip space; passes them on for gradients.
pub(super) const PATH_VS: &str = r#"#version 300 es
layout(location = 0) in vec2 a_pos;
uniform mat3 u_matrix;
uniform vec2 u_resolution;
out vec2 v_local;
void main() {
    v_local = a_pos;
    vec2 p = (u_matrix * vec3(a_pos, 1.0)).xy;
    vec2 clip = p / u_resolution * 2.0 - 1.0;
    gl_Position = vec4(clip.x, -clip.y, 0.0, 1.0);
}
"#;

/// Solid color or gradient, premultiplied output.
pub(super) const PATH_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_local;
uniform int u_kind;        // 0 solid, 1 linear, 2 radial
uniform vec4 u_color;      // premultiplied, opacity applied
uniform vec4 u_gradient;   // linear: start.xy, end.xy; radial: center.xy, radius
uniform float u_opacity;   // gradients only
uniform sampler2D u_ramp;  // 256x1, premultiplied
out vec4 o_color;
void main() {
    if (u_kind == 0) {
        o_color = u_color;
        return;
    }
    float t;
    if (u_kind == 1) {
        vec2 d = u_gradient.zw - u_gradient.xy;
        float len2 = dot(d, d);
        t = len2 > 0.0 ? dot(v_local - u_gradient.xy, d) / len2 : 0.0;
    } else {
        t = u_gradient.z > 0.0 ? length(v_local - u_gradient.xy) / u_gradient.z : 1.0;
    }
    // Sample texel centers: t = 0 is texel 0, t = 1 is texel 255.
    float u = (clamp(t, 0.0, 1.0) * 255.0 + 0.5) / 256.0;
    o_color = texture(u_ramp, vec2(u, 0.5)) * u_opacity;
}
"#;

/// Draws a layer texture into a device-pixel rectangle.
pub(super) const COMPOSITE_VS: &str = r#"#version 300 es
layout(location = 0) in vec2 a_pos;  // unit quad
uniform vec4 u_rect;                 // x0, y0, x1, y1 in device pixels
uniform vec2 u_resolution;
out vec2 v_uv;
void main() {
    vec2 p = mix(u_rect.xy, u_rect.zw, a_pos);
    // The layer texture was rendered with the same y flip, so row 0 is the
    // bottom of the surface.
    v_uv = vec2(p.x / u_resolution.x, 1.0 - p.y / u_resolution.y);
    vec2 clip = p / u_resolution * 2.0 - 1.0;
    gl_Position = vec4(clip.x, -clip.y, 0.0, 1.0);
}
"#;

pub(super) const COMPOSITE_FS: &str = r#"#version 300 es
precision mediump float;
in vec2 v_uv;
uniform sampler2D u_texture;
uniform float u_opacity;
out vec4 o_color;
void main() {
    o_color = texture(u_texture, v_uv) * u_opacity;
}
"#;

/// # Safety
/// `gl` must be a valid, current context.
pub(super) unsafe fn link_program(
    gl: &glow::Context,
    vs: &str,
    fs: &str,
) -> Result<glow::Program, String> {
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
                gl.delete_program(program);
                return Err(format!("shader compile failed: {log}"));
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.bind_attrib_location(program, POSITION, "a_pos");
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
