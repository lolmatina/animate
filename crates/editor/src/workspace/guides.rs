//! Guides: dragged out of the rulers, moved with the Select tool, removed by
//! dragging them back onto their ruler. Each belongs to an artboard (stored
//! in artboard coordinates) and is drawn across it. Every change is one undo
//! step (`setArtboard` with the new guide list).

use animate_geometry::PathData;

use super::{
    CursorHint, Drag, GUIDE, OverlayItem, Pointer, Workspace, artboard_rect, crisp, guide_axis,
    rulers::RULER_SIZE, segment, stroke,
};
use crate::{
    model::*,
    snap::{SnapMark, Snapper},
};

/// How close (CSS px) the pointer must come to grab a guide.
const GUIDE_SLOP: f32 = 4.0;

pub(crate) struct GuideDrag {
    pub axis: Axis,
    /// The guide being moved, or `None` for a new one.
    from: Option<(ArtboardKey, usize)>,
    /// Canvas value on the guide's axis.
    value: f32,
    /// The pointer is over the guide's ruler: releasing removes it.
    over_ruler: bool,
    /// Canvas point under the pointer.
    at: [f32; 2],
    snap: Option<Box<Snapper>>,
}

pub(super) fn cursor(axis: Axis) -> CursorHint {
    match axis {
        // A vertical guide moves sideways.
        Axis::X => CursorHint::Resize(0),
        Axis::Y => CursorHint::Resize(90),
    }
}

impl Workspace {
    /// True when `pos` (screen) is on a ruler.
    pub(super) fn in_rulers(&self, pos: [f32; 2]) -> bool {
        self.rulers && (pos[0] < RULER_SIZE || pos[1] < RULER_SIZE)
    }

    /// A press on a ruler starts a new guide (the top ruler makes horizontal
    /// guides, the left one vertical guides). The corner does nothing.
    pub(super) fn ruler_press(&mut self, pos: [f32; 2]) -> Option<Drag> {
        if !self.in_rulers(pos) {
            return None;
        }
        let axis = match (pos[0] < RULER_SIZE, pos[1] < RULER_SIZE) {
            // The corner pans.
            (true, true) => return Some(Drag::Pan { last: pos }),
            (false, true) => Axis::Y,
            _ => Axis::X,
        };
        let at = self.camera.to_canvas(pos);
        Some(Drag::Guide(GuideDrag {
            axis,
            from: None,
            value: at[guide_axis(axis)],
            over_ruler: true,
            at,
            snap: Some(self.snapper(&[], None)),
        }))
    }

    /// The guide under `pos` (screen): its artboard, index and axis.
    pub(super) fn guide_at(&self, pos: [f32; 2]) -> Option<(ArtboardKey, usize, Axis)> {
        if self.in_rulers(pos) {
            return None;
        }
        let doc = self.editor.doc();
        let all: Vec<_> = doc.artboards().collect();
        for (key, a) in all.into_iter().rev() {
            let r = artboard_rect(a);
            let (min, max) = (self.camera.to_screen(r.min), self.camera.to_screen(r.max));
            for (i, g) in a.data.guides.iter().enumerate().rev() {
                let axis = guide_axis(g.axis);
                let other = 1 - axis;
                let s = (a.data.position[axis] + g.position - [self.camera.x, self.camera.y][axis])
                    * self.camera.zoom;
                if (pos[axis] - s).abs() <= GUIDE_SLOP
                    && pos[other] >= min[other]
                    && pos[other] <= max[other]
                {
                    return Some((key, i, g.axis));
                }
            }
        }
        None
    }

    pub(super) fn guide_press(&mut self, pos: [f32; 2]) -> Option<Drag> {
        let (artboard, index, axis) = self.guide_at(pos)?;
        let a = self.editor.doc().artboard(artboard)?;
        let value = a.data.position[guide_axis(axis)] + a.data.guides[index].position;
        let mut snap = self.snapper(&[], None);
        // The moved guide is no target for itself.
        snap.drop_guide(guide_axis(axis), value);
        Some(Drag::Guide(GuideDrag {
            axis,
            from: Some((artboard, index)),
            value,
            over_ruler: false,
            at: self.camera.to_canvas(pos),
            snap: Some(snap),
        }))
    }

    pub(super) fn guide_drag(
        &mut self,
        mut g: GuideDrag,
        p: Pointer,
        marks: &mut Vec<SnapMark>,
    ) -> GuideDrag {
        let pos = p.pos();
        let axis = guide_axis(g.axis);
        g.at = self.camera.to_canvas(pos);
        g.over_ruler = self.rulers && pos[axis] < RULER_SIZE;
        let raw = g.at[axis];
        g.value = match (&g.snap, p.ctrl) {
            (Some(s), false) => s.snap_value(axis, raw, [g.at[1 - axis], g.at[1 - axis]], marks),
            _ => raw,
        };
        g
    }

    /// Where a guide being dragged lands: its artboard and its position in
    /// artboard coordinates.
    fn guide_target(&self, g: &GuideDrag) -> Option<(ArtboardKey, f32)> {
        let axis = guide_axis(g.axis);
        let doc = self.editor.doc();
        let key = match g.from {
            Some((k, _)) => k,
            None => self.artboard_at(g.at).or_else(|| {
                doc.meta.active_artboard.filter(|&k| {
                    doc.artboard(k).is_some_and(|a| {
                        let r = artboard_rect(a);
                        (r.min[axis]..=r.max[axis]).contains(&g.value)
                    })
                })
            })?,
        };
        let a = doc.artboard(key)?;
        Some((key, g.value - a.data.position[axis]))
    }

    pub(super) fn guide_finish(&mut self, g: GuideDrag) {
        let target = if g.over_ruler {
            None
        } else {
            self.guide_target(&g)
        };
        let (label, artboard, guides) = match (g.from, target) {
            (Some((k, i)), None) => {
                let Some(a) = self.editor.doc().artboard(k) else {
                    return;
                };
                let mut guides = a.data.guides.clone();
                guides.remove(i);
                ("Remove guide", k, guides)
            }
            (Some((k, i)), Some((_, position))) => {
                let Some(a) = self.editor.doc().artboard(k) else {
                    return;
                };
                let mut guides = a.data.guides.clone();
                guides[i].position = position;
                ("Move guide", k, guides)
            }
            (None, Some((k, position))) => {
                let Some(a) = self.editor.doc().artboard(k) else {
                    return;
                };
                let mut guides = a.data.guides.clone();
                guides.push(Guide {
                    axis: g.axis,
                    position,
                });
                ("Add guide", k, guides)
            }
            (None, None) => return,
        };
        let result = self.editor.apply(label, |tx| {
            let mut data = tx.doc().artboard(artboard).expect("live").data.clone();
            data.guides = guides;
            tx.set_artboard(artboard, data)
        });
        self.report(result);
    }

    pub(super) fn guide_overlay(&self, items: &mut Vec<OverlayItem>) {
        let moving = match &self.drag {
            Some(Drag::Guide(g)) => Some(g),
            _ => None,
        };
        let hidden = moving.and_then(|g| g.from);
        for (key, a) in self.editor.doc().artboards() {
            let r = artboard_rect(a);
            for (i, g) in a.data.guides.iter().enumerate() {
                if hidden == Some((key, i)) {
                    continue;
                }
                let axis = guide_axis(g.axis);
                items.push(self.guide_line(axis, a.data.position[axis] + g.position, r.min, r.max));
            }
        }
        if let Some(g) = moving.filter(|g| !g.over_ruler) {
            let axis = guide_axis(g.axis);
            let doc = self.editor.doc();
            let (min, max) = match self.guide_target(g).and_then(|(k, _)| doc.artboard(k)) {
                Some(a) => {
                    let r = artboard_rect(a);
                    (r.min, r.max)
                }
                None => {
                    let v = self.view_rect();
                    (v.min, v.max)
                }
            };
            items.push(self.guide_line(axis, g.value, min, max));
        }
    }

    /// A guide at canvas `value` on `axis`, across `min..max` on the other.
    fn guide_line(&self, axis: usize, value: f32, min: [f32; 2], max: [f32; 2]) -> OverlayItem {
        let (mut a, mut b) = (min, max);
        a[axis] = value;
        b[axis] = value;
        let path: PathData = segment(
            crisp(self.camera.to_screen(a)),
            crisp(self.camera.to_screen(b)),
        );
        stroke(path, GUIDE, 1.0)
    }
}
