//! Rulers (`docs/design/phase-2-editor.md` §5.1): two strips along the top
//! and left edges of the canvas, drawn by the host with Canvas2D from the
//! display lists built here. Numbers are canvas units from the active
//! artboard's top-left corner.

use super::Workspace;

/// Ruler thickness (CSS px).
pub const RULER_SIZE: f32 = 20.0;
/// Least space between labeled ticks (CSS px).
const LABEL_SPACING: f32 = 50.0;

/// What a ruler item is colored as; the host maps roles to theme colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulerRole {
    Background,
    Border,
    Tick,
    Text,
    /// The selection's extent.
    Selection,
}

impl RulerRole {
    pub fn name(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Border => "border",
            Self::Tick => "tick",
            Self::Text => "text",
            Self::Selection => "selection",
        }
    }
}

/// One drawing command, in the ruler canvas's CSS px.
#[derive(Clone, Debug, PartialEq)]
pub enum RulerItem {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        role: RulerRole,
    },
    Line {
        from: [f32; 2],
        to: [f32; 2],
        role: RulerRole,
    },
    /// Left-aligned, vertically centered at `at`; `vertical` text reads
    /// bottom to top and ends at `at` (it extends downward from there).
    Text {
        at: [f32; 2],
        text: String,
        vertical: bool,
        role: RulerRole,
    },
}

impl std::fmt::Display for RulerItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rect { x, y, w, h, role } => {
                write!(f, "rect {x} {y} {w} {h} {}", role.name())
            }
            Self::Line { from, to, role } => write!(
                f,
                "line {} {} {} {} {}",
                from[0],
                from[1],
                to[0],
                to[1],
                role.name()
            ),
            Self::Text {
                at,
                text,
                vertical,
                role,
            } => write!(
                f,
                "text {} {} {text:?}{} {}",
                at[0],
                at[1],
                if *vertical { " vertical" } else { "" },
                role.name()
            ),
        }
    }
}

/// Tick spacing in canvas units: the smallest 1, 2 or 5 × 10ⁿ that puts
/// labels at least [`LABEL_SPACING`] apart, and the minor step.
fn steps(zoom: f32) -> (f64, f64) {
    let min = f64::from(LABEL_SPACING / zoom);
    let mut base = 10f64.powf(min.log10().floor());
    loop {
        for m in [1.0, 2.0, 5.0] {
            let step = base * m;
            if step >= min {
                let minor = [10.0, 5.0, 2.0]
                    .into_iter()
                    .map(|d| step / d)
                    .find(|s| s * f64::from(zoom) >= 5.0)
                    .unwrap_or(step);
                return (step, minor);
            }
        }
        base *= 10.0;
    }
}

fn label(v: f64) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        "0".into()
    } else {
        format!("{rounded}")
    }
}

impl Workspace {
    /// The top and left rulers' display lists (empty when rulers are off).
    pub fn ruler_items(&self) -> (Vec<RulerItem>, Vec<RulerItem>) {
        if !self.rulers {
            return (Vec::new(), Vec::new());
        }
        let doc = self.editor.doc();
        let origin = doc
            .meta
            .active_artboard
            .and_then(|a| doc.artboard(a))
            .map_or([0.0, 0.0], |a| a.data.position);
        let selection = self.selection_bounds();
        let (step, minor) = steps(self.camera.zoom);
        let mut lists = [Vec::new(), Vec::new()];
        for (axis, items) in lists.iter_mut().enumerate() {
            let length = self.viewport[axis];
            let start = RULER_SIZE * (axis as f32);
            let camera = [self.camera.x, self.camera.y][axis];
            let zoom = self.camera.zoom;
            let screen = |v: f64| ((v as f32 + origin[axis] - camera) * zoom).round() + 0.5;
            let rect = |a: f32, b: f32, role| {
                if axis == 0 {
                    RulerItem::Rect {
                        x: a,
                        y: 0.0,
                        w: b - a,
                        h: RULER_SIZE,
                        role,
                    }
                } else {
                    RulerItem::Rect {
                        x: 0.0,
                        y: a,
                        w: RULER_SIZE,
                        h: b - a,
                        role,
                    }
                }
            };
            let line = |along: f32, from: f32, to: f32| {
                if axis == 0 {
                    RulerItem::Line {
                        from: [along, from],
                        to: [along, to],
                        role: RulerRole::Tick,
                    }
                } else {
                    RulerItem::Line {
                        from: [from, along],
                        to: [to, along],
                        role: RulerRole::Tick,
                    }
                }
            };
            items.push(rect(0.0, length, RulerRole::Background));
            if let Some(b) = selection {
                let a = (b.min[axis] - camera) * zoom;
                let z = (b.max[axis] - camera) * zoom;
                if z > start && a < length {
                    items.push(rect(a.max(start), z.min(length), RulerRole::Selection));
                }
            }
            // Visible values relative to the origin.
            let lo = f64::from(camera - origin[axis] + start / zoom);
            let hi = f64::from(camera - origin[axis] + length / zoom);
            let first = (lo / minor).floor() as i64;
            let last = (hi / minor).ceil() as i64;
            let per_major = (step / minor).round() as i64;
            for i in first..=last {
                let v = i as f64 * minor;
                let s = screen(v);
                if s < start || s > length {
                    continue;
                }
                if i.rem_euclid(per_major) == 0 {
                    items.push(line(s, 0.0, RULER_SIZE));
                    let at = if axis == 0 {
                        [s + 3.0, RULER_SIZE / 2.0 - 2.0]
                    } else {
                        [RULER_SIZE / 2.0 - 2.0, s + 3.0]
                    };
                    items.push(RulerItem::Text {
                        at,
                        text: label(v),
                        vertical: axis == 1,
                        role: RulerRole::Text,
                    });
                } else {
                    items.push(line(s, RULER_SIZE - 4.0, RULER_SIZE));
                }
            }
            // The inner edge.
            let edge = RULER_SIZE - 0.5;
            items.push(if axis == 0 {
                RulerItem::Line {
                    from: [0.0, edge],
                    to: [length, edge],
                    role: RulerRole::Border,
                }
            } else {
                RulerItem::Line {
                    from: [edge, start],
                    to: [edge, length],
                    role: RulerRole::Border,
                }
            });
        }
        let [mut top, left] = lists;
        // The corner square, over the left ruler's end.
        top.push(RulerItem::Rect {
            x: 0.0,
            y: 0.0,
            w: RULER_SIZE,
            h: RULER_SIZE,
            role: RulerRole::Background,
        });
        top.push(RulerItem::Line {
            from: [RULER_SIZE - 0.5, 0.0],
            to: [RULER_SIZE - 0.5, RULER_SIZE],
            role: RulerRole::Border,
        });
        (top, left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_keep_labels_apart() {
        assert_eq!(steps(1.0), (50.0, 5.0));
        assert_eq!(steps(2.0), (50.0, 5.0));
        assert_eq!(steps(0.5), (100.0, 10.0));
        assert_eq!(steps(0.1), (500.0, 50.0));
        assert_eq!(steps(10.0), (5.0, 0.5));
        let (step, minor) = steps(256.0);
        assert!(step * 256.0 >= 50.0 && minor > 0.0);
    }

    #[test]
    fn labels_are_short() {
        assert_eq!(label(-0.0), "0");
        assert_eq!(label(150.0), "150");
        assert_eq!(label(0.30000000000000004), "0.3");
    }
}
