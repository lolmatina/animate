//! wasm-bindgen bindings for the AniMate runtime.
//!
//! Phase 1, milestones 2–3: exposes [`Player`], which plays a file on a
//! canvas with the Canvas2D or WebGL2 backend. The real runtime API (shared
//! engine and scheduler) arrives in milestone 4.

// The bindings only make sense in the browser; on native targets (for
// `cargo test --workspace`) this crate compiles to nothing.
#![cfg(target_arch = "wasm32")]

mod player;

pub use player::Player;
