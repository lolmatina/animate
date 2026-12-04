//! AniMate editor core: document model, ops and commands, undo/redo,
//! selection, the runtime projection, and project/runtime file I/O. Editor
//! only, never a dependency of the runtime. Native and testable; the browser
//! bindings are in `animate-editor-wasm`.
//!
//! See `docs/design/phase-2-editor.md`:
//! - [`model`]: the [`Document`], with stable keys (§1.1).
//! - [`ops`]: primitive edits that return their inverse (§2.1).
//! - [`Editor`]: transactions, gestures, history and selection (§2).
//! - [`commands`]: checked high-level edits on a transaction.
//! - [`Projection`]: the document as an `animate_core` template and instance
//!   per artboard (§1.2).
//! - [`io`]: open, save (project file) and export (runtime file) (§7).
//! - [`ChangeSet`]: what changed, for the host (§3).
//! - [`svg`]: SVG import with `usvg` (§7.1).

mod changes;
pub mod clipboard;
pub mod commands;
pub mod easing;
mod editor;
pub mod geom;
pub mod io;
pub mod json;
pub mod keying;
pub mod model;
pub mod ops;
pub mod path;
mod projection;
pub mod snap;
mod structure;
pub mod svg;
pub mod workspace;

pub use changes::ChangeSet;
pub use clipboard::Clipboard;
pub use editor::{EditError, Editor, HISTORY_LIMIT, Selection, Tx};
pub use keying::{EditMode, animatable_props, prop_value, set_prop_value};
pub use model::*;
pub use projection::{Projection, Update};
pub use snap::SnapSettings;
pub use workspace::{
    Camera, CursorHint, OverlayItem, Pointer, Tool, Workspace,
    animate::DEFAULT_FPS,
    graph::{CURVES_RULER, CurveTrack, FLAT_BOX, HandleSide},
    rulers::{RULER_SIZE, RulerItem, RulerRole},
    timeline::{KeyShape, ROW_HEIGHT, TIMELINE_RULER, TimelineItem, TimelineRole, TimelineRow},
};
