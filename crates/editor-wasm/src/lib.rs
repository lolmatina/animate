//! wasm-bindgen bindings for the AniMate editor.
//!
//! Exposes [`EditorApp`]: the editor [`Workspace`](animate_editor::Workspace)
//! (document, tools, camera) and its WebGL2 canvas, which draws every
//! artboard with the runtime's `Scene` + `GlRenderer` and the overlay on top
//! (`docs/design/phase-2-editor.md` §3, §5.1). The app's frame loop calls
//! [`EditorApp::frame`]; panels talk to it in JSON.

// The bindings only make sense in the browser; on native targets (for
// `cargo test --workspace`) this crate compiles to nothing.
#![cfg(target_arch = "wasm32")]

mod app;

pub use app::{EditorApp, check_file};
