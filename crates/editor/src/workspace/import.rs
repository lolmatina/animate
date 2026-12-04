//! SVG import into the workspace: target, placement, one undo step, and the
//! camera (`docs/design/phase-2-editor.md`, "Milestone 8 plan").

use animate_geometry::Rect;

use super::{FIT_MARGIN, Workspace, artboard_rect};
use crate::{
    io::next_artboard_position,
    svg::{self, Placement, SvgInfo, SvgResult, SvgTarget},
};

impl Workspace {
    /// Parses and maps an SVG without editing (the import dialog).
    pub fn inspect_svg(&self, bytes: &[u8], name: &str) -> Result<SvgInfo, String> {
        svg::parse(bytes, name).map(|i| i.info)
    }

    /// Imports an SVG as one undo step ("Import SVG", or "Paste SVG" when
    /// `paste`). Its group becomes the selection; a new artboard is brought
    /// into view. A failure leaves its message in the status.
    pub fn import_svg(
        &mut self,
        bytes: &[u8],
        name: &str,
        target: SvgTarget,
        paste: bool,
    ) -> Result<SvgResult, String> {
        self.end_gestures();
        let import = match svg::parse(bytes, name) {
            Ok(i) if i.is_empty() => Err("Nothing in this SVG can be imported.".to_owned()),
            other => other,
        };
        let import = import.inspect_err(|e| self.say(e))?;
        let placement = self.placement(target);
        let new_artboard = matches!(placement, Placement::NewArtboard { .. });
        let label = if paste { "Paste SVG" } else { "Import SVG" };
        let result = self
            .editor
            .apply(label, |tx| tx.import_svg(&import, placement));
        let (artboard, node) = match result {
            Ok(r) => r,
            Err(e) => {
                let message = e.to_string();
                self.say(&message);
                return Err(message);
            }
        };
        // Collect at once, as JSON edits do, so the active artboard follows
        // the new selection before the host queries it.
        self.collect();
        if new_artboard {
            let rect = artboard_rect(&self.editor.doc().artboards[artboard]);
            self.reveal(rect);
        }
        Ok(SvgResult {
            info: import.info,
            artboard,
            node,
            new_artboard,
        })
    }

    fn placement(&self, target: SvgTarget) -> Placement {
        let doc = self.editor.doc();
        let live = |a: &crate::ArtboardKey| doc.artboard(*a).is_some_and(|a| a.attached);
        let new = Placement::NewArtboard {
            position: next_artboard_position(doc),
        };
        let center = |artboard: crate::ArtboardKey| {
            let a = &doc.artboards[artboard].data;
            Placement::Artboard {
                artboard,
                center: [a.width / 2.0, a.height / 2.0],
            }
        };
        match target {
            SvgTarget::Artboard(a) => a
                .or(doc.meta.active_artboard)
                .filter(live)
                .or_else(|| doc.artboards().next().map(|(k, _)| k))
                .map_or(new, center),
            SvgTarget::New => new,
            SvgTarget::At(screen) => {
                let p = self.camera.to_canvas(screen);
                match self.artboard_at(p) {
                    Some(artboard) => {
                        let [x, y] = doc.artboards[artboard].data.position;
                        Placement::Artboard {
                            artboard,
                            center: [p[0] - x, p[1] - y],
                        }
                    }
                    None => Placement::NewArtboard { position: p },
                }
            }
        }
    }

    /// Brings a canvas rectangle into view: nothing when it is visible,
    /// else centered at the same zoom, or fitted when it is too large.
    fn reveal(&mut self, r: Rect) {
        let view = self.view_rect();
        let inside = r.min[0] >= view.min[0]
            && r.min[1] >= view.min[1]
            && r.max[0] <= view.max[0]
            && r.max[1] <= view.max[1];
        if inside {
            return;
        }
        let [vw, vh] = self.viewport;
        let zoom = self.camera.zoom;
        if r.width() * zoom > vw - 2.0 * FIT_MARGIN || r.height() * zoom > vh - 2.0 * FIT_MARGIN {
            self.fit_rect(r);
            return;
        }
        self.camera.x = (r.min[0] + r.max[0]) / 2.0 - vw / (2.0 * zoom);
        self.camera.y = (r.min[1] + r.max[1]) / 2.0 - vh / (2.0 * zoom);
        self.view_moved();
    }
}
