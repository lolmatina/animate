//! Fill and stroke styles: CSS color strings and `CanvasGradient` objects,
//! cached by value so static paints never format a string or build a
//! gradient again. An entry not used in the current frame is recycled for a
//! new value, so animated paints reuse slots instead of growing the cache.

use animate_core::{Color, GradientStop, PaintKind};
use animate_render::gradient_color;
use wasm_bindgen::JsValue;
use web_sys::CanvasRenderingContext2d;

pub(crate) struct StyleCache {
    colors: Vec<ColorEntry>,
    gradients: Vec<GradientEntry>,
    /// Ids identify a style value for the per-context state cache. Every new
    /// or recycled entry gets a fresh id.
    next_id: u32,
}

struct ColorEntry {
    /// Straight-alpha RGBA8, packed as `0xRRGGBBAA`.
    rgba: u32,
    value: JsValue,
    id: u32,
    frame: u64,
}

struct GradientEntry {
    geometry: Geometry,
    stops: Vec<GradientStop>,
    value: JsValue,
    id: u32,
    frame: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Geometry {
    Linear { start: [f32; 2], end: [f32; 2] },
    Radial { center: [f32; 2], radius: f32 },
}

impl StyleCache {
    pub fn new() -> Self {
        Self {
            colors: Vec::new(),
            gradients: Vec::new(),
            next_id: 0,
        }
    }

    /// The style for a paint, as `(id, value)` for `fillStyle`/`strokeStyle`,
    /// or `None` when the paint draws nothing. `ctx` creates gradients.
    pub fn get(
        &mut self,
        ctx: &CanvasRenderingContext2d,
        kind: &PaintKind,
        stops: &[GradientStop],
        frame: u64,
    ) -> Option<(u32, &JsValue)> {
        let geometry = match *kind {
            PaintKind::Solid(color) => return self.color(color, frame),
            // Canvas2D paints nothing for these degenerate gradients; the GL
            // shader uses the color at t = 0 (linear) or t = 1 (radial). Match
            // GL so both backends look the same.
            PaintKind::Linear { start, end, .. } if start == end => {
                return self.color(gradient_color(stops, 0.0), frame);
            }
            PaintKind::Radial { radius, .. } if radius.is_nan() || radius <= 0.0 => {
                return self.color(gradient_color(stops, 1.0), frame);
            }
            PaintKind::Linear { start, end, .. } => Geometry::Linear { start, end },
            PaintKind::Radial { center, radius, .. } => Geometry::Radial { center, radius },
        };
        self.gradient(ctx, geometry, stops, frame)
    }

    fn color(&mut self, color: Color, frame: u64) -> Option<(u32, &JsValue)> {
        let rgba = pack(color);
        if rgba & 0xFF == 0 {
            return None;
        }
        let index = match self.colors.iter().position(|e| e.rgba == rgba) {
            Some(i) => i,
            None => {
                let entry = ColorEntry {
                    rgba,
                    value: JsValue::from_str(&css_color(rgba)),
                    id: self.next_id(),
                    frame,
                };
                recycle_or_push(&mut self.colors, entry, |e| e.frame < frame)
            }
        };
        let entry = &mut self.colors[index];
        entry.frame = frame;
        Some((entry.id, &entry.value))
    }

    fn gradient(
        &mut self,
        ctx: &CanvasRenderingContext2d,
        geometry: Geometry,
        stops: &[GradientStop],
        frame: u64,
    ) -> Option<(u32, &JsValue)> {
        let found = self
            .gradients
            .iter()
            .position(|e| e.geometry == geometry && e.stops == stops);
        let index = match found {
            Some(i) => i,
            None => {
                let entry = GradientEntry {
                    geometry,
                    stops: stops.to_vec(),
                    value: build_gradient(ctx, geometry, stops)?,
                    id: self.next_id(),
                    frame,
                };
                recycle_or_push(&mut self.gradients, entry, |e| e.frame < frame)
            }
        };
        let entry = &mut self.gradients[index];
        entry.frame = frame;
        Some((entry.id, &entry.value))
    }

    fn next_id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1);
        self.next_id
    }
}

/// Replaces the first entry `stale` accepts, else appends. Returns the index.
fn recycle_or_push<T>(entries: &mut Vec<T>, entry: T, stale: impl Fn(&T) -> bool) -> usize {
    match entries.iter().position(stale) {
        Some(i) => {
            entries[i] = entry;
            i
        }
        None => {
            entries.push(entry);
            entries.len() - 1
        }
    }
}

fn build_gradient(
    ctx: &CanvasRenderingContext2d,
    geometry: Geometry,
    stops: &[GradientStop],
) -> Option<JsValue> {
    let gradient = match geometry {
        Geometry::Linear { start, end } => ctx.create_linear_gradient(
            start[0].into(),
            start[1].into(),
            end[0].into(),
            end[1].into(),
        ),
        Geometry::Radial { center, radius } => {
            let [x, y] = center.map(f64::from);
            ctx.create_radial_gradient(x, y, 0.0, x, y, radius.into())
                .ok()?
        }
    };
    for stop in stops {
        // `addColorStop` throws outside [0, 1]; animated offsets can overshoot.
        if stop.offset.is_finite() {
            let color = css_color(pack(stop.color));
            gradient
                .add_color_stop(stop.offset.clamp(0.0, 1.0), &color)
                .ok()?;
        }
    }
    Some(gradient.into())
}

/// Straight-alpha RGBA8 (Canvas2D colors have 8 bits per channel anyway).
fn pack(c: Color) -> u32 {
    [c.r, c.g, c.b, c.a].into_iter().fold(0, |acc, v| {
        (acc << 8) | (v.clamp(0.0, 1.0) * 255.0).round() as u32
    })
}

/// `#rrggbbaa`.
fn css_color(rgba: u32) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(9);
    s.push('#');
    for shift in [28, 24, 20, 16, 12, 8, 4, 0] {
        s.push(HEX[(rgba >> shift) as usize & 0xF] as char);
    }
    s
}
