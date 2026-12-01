//! AniMate geometry: paths, bounds and tessellation.
//!
//! - [`build_path`] turns a node's [`Shape`](animate_core::Shape) into a
//!   backend-neutral [`PathData`] once per template.
//! - [`fill_mesh`] and [`stroke_mesh`] tessellate a path into triangles (with
//!   `lyon`) for GPU backends. Canvas2D uses [`PathData`] directly.
//! - [`Rect`] is an axis-aligned box used for bounds and layers.

mod path;
mod rect;
mod tessellate;

pub use path::{PathData, Verb, build_path};
pub use rect::Rect;
pub use tessellate::{Mesh, fill_mesh, stroke_mesh};
