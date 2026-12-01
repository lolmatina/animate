//! Gradient color ramps: 256x1 textures, cached by stop contents.

use animate_core::GradientStop;
use glow::HasContext;

pub(super) const RAMP_WIDTH: usize = 256;

pub(super) struct RampCache {
    entries: Vec<Entry>,
    pixels: Vec<u8>,
}

struct Entry {
    stops: Vec<GradientStop>,
    texture: glow::Texture,
    /// Last frame the ramp was used in. Ramps not used in the current frame
    /// are recycled for new stops (animated gradients).
    frame: u64,
}

impl RampCache {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            pixels: vec![0; RAMP_WIDTH * 4],
        }
    }

    /// Returns a texture for `stops`, creating or updating one if needed.
    ///
    /// # Safety
    /// `gl` must be the valid, current context the cache was used with.
    pub unsafe fn texture(
        &mut self,
        gl: &glow::Context,
        stops: &[GradientStop],
        frame: u64,
    ) -> Option<glow::Texture> {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.stops == stops) {
            entry.frame = frame;
            return Some(entry.texture);
        }
        ramp_pixels(stops, &mut self.pixels);
        let pixels = glow::PixelUnpackData::Slice(Some(&self.pixels));
        // SAFETY: forwarded from the caller; the texture belongs to `gl`.
        unsafe {
            if let Some(entry) = self.entries.iter_mut().find(|e| e.frame < frame) {
                gl.bind_texture(glow::TEXTURE_2D, Some(entry.texture));
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    RAMP_WIDTH as i32,
                    1,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    pixels,
                );
                entry.stops.clear();
                entry.stops.extend_from_slice(stops);
                entry.frame = frame;
                return Some(entry.texture);
            }
            let texture = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                RAMP_WIDTH as i32,
                1,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                pixels,
            );
            for (param, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, param, value as i32);
            }
            self.entries.push(Entry {
                stops: stops.to_vec(),
                texture,
                frame,
            });
            Some(texture)
        }
    }

    /// # Safety
    /// `gl` must be the valid, current context the cache was used with.
    pub unsafe fn delete_all(&mut self, gl: &glow::Context) {
        for entry in self.entries.drain(..) {
            // SAFETY: forwarded from the caller.
            unsafe { gl.delete_texture(entry.texture) };
        }
    }
}

/// Fills `out` (RGBA8, premultiplied) with the gradient sampled at 256 evenly
/// spaced offsets. Colors interpolate in straight alpha, like keyframes; each
/// texel is premultiplied afterwards.
pub(super) fn ramp_pixels(stops: &[GradientStop], out: &mut [u8]) {
    for (i, texel) in out.chunks_exact_mut(4).enumerate() {
        let t = i as f32 / (RAMP_WIDTH - 1) as f32;
        let k = stops.partition_point(|s| s.offset <= t);
        let color = match (k.checked_sub(1).map(|j| &stops[j]), stops.get(k)) {
            (Some(a), Some(b)) if b.offset > a.offset => a
                .color
                .lerp(b.color, (t - a.offset) / (b.offset - a.offset)),
            (_, Some(b)) => b.color,
            (Some(a), None) => a.color,
            (None, None) => animate_core::Color::TRANSPARENT,
        };
        let premultiplied = crate::scene::premultiply(color, 1.0);
        for (byte, channel) in texel.iter_mut().zip(premultiplied) {
            *byte = (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use animate_core::Color;

    fn stop(offset: f32, r: f32, a: f32) -> GradientStop {
        GradientStop {
            offset,
            color: Color::rgba(r, 0.0, 0.0, a),
        }
    }

    fn texel(pixels: &[u8], i: usize) -> [u8; 4] {
        pixels[i * 4..i * 4 + 4].try_into().unwrap()
    }

    #[test]
    fn clamps_outside_stops_and_interpolates_between() {
        let mut px = vec![0; RAMP_WIDTH * 4];
        ramp_pixels(&[stop(0.2, 0.0, 1.0), stop(0.8, 1.0, 1.0)], &mut px);
        assert_eq!(texel(&px, 0), [0, 0, 0, 255]);
        assert_eq!(texel(&px, 255), [255, 0, 0, 255]);
        // t = 0.5 is exactly halfway between the stops: texel 127.5.
        let mid = texel(&px, 128)[0];
        assert!((126..=130).contains(&mid), "{mid}");
    }

    #[test]
    fn premultiplies_after_straight_interpolation() {
        let mut px = vec![0; RAMP_WIDTH * 4];
        ramp_pixels(&[stop(0.0, 1.0, 1.0), stop(1.0, 1.0, 0.0)], &mut px);
        // Red stays red while fading: straight r = 1 at every texel, so the
        // premultiplied r equals alpha.
        let [r, _, _, a] = texel(&px, 100);
        assert_eq!(r, a);
    }

    #[test]
    fn equal_offsets_make_a_hard_edge() {
        let mut px = vec![0; RAMP_WIDTH * 4];
        ramp_pixels(&[stop(0.5, 0.0, 1.0), stop(0.5, 1.0, 1.0)], &mut px);
        assert_eq!(texel(&px, 127)[0], 0);
        assert_eq!(texel(&px, 128)[0], 255);
    }
}
