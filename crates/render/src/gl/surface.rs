//! Offscreen surfaces for layers.

use glow::HasContext;

/// A multisampled color + stencil target, and a single-sampled texture it is
/// resolved into before compositing. Surfaces are the size of the frame and
/// pooled per nesting depth; layers clip their drawing to their bounds with
/// the scissor test, so only the bounds are cleared, resolved and composited.
pub(super) struct Surface {
    pub msaa: glow::Framebuffer,
    color: glow::Renderbuffer,
    stencil: glow::Renderbuffer,
    pub resolve: glow::Framebuffer,
    pub texture: glow::Texture,
    pub width: u32,
    pub height: u32,
}

impl Surface {
    /// # Safety
    /// `gl` must be a valid, current context.
    pub unsafe fn new(
        gl: &glow::Context,
        width: u32,
        height: u32,
        samples: i32,
    ) -> Result<Self, String> {
        let (w, h) = (width as i32, height as i32);
        // SAFETY: forwarded from the caller.
        unsafe {
            let color = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, glow::RGBA8, w, h);
            let stencil = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(stencil));
            gl.renderbuffer_storage_multisample(
                glow::RENDERBUFFER,
                samples,
                glow::DEPTH24_STENCIL8,
                w,
                h,
            );
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);

            let msaa = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(msaa));
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(color),
            );
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::DEPTH_STENCIL_ATTACHMENT,
                glow::RENDERBUFFER,
                Some(stencil),
            );
            let msaa_status = gl.check_framebuffer_status(glow::FRAMEBUFFER);

            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            for (param, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, param, value as i32);
            }
            let resolve = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(resolve));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            let resolve_status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);

            let surface = Self {
                msaa,
                color,
                stencil,
                resolve,
                texture,
                width,
                height,
            };
            if msaa_status != glow::FRAMEBUFFER_COMPLETE
                || resolve_status != glow::FRAMEBUFFER_COMPLETE
            {
                surface.delete(gl);
                return Err(format!(
                    "layer framebuffer incomplete: {msaa_status:#x} / {resolve_status:#x}"
                ));
            }
            Ok(surface)
        }
    }

    /// # Safety
    /// `gl` must be the valid, current context the surface was created on.
    pub unsafe fn delete(&self, gl: &glow::Context) {
        // SAFETY: forwarded from the caller.
        unsafe {
            gl.delete_framebuffer(self.msaa);
            gl.delete_framebuffer(self.resolve);
            gl.delete_renderbuffer(self.color);
            gl.delete_renderbuffer(self.stencil);
            gl.delete_texture(self.texture);
        }
    }
}
