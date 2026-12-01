//! wasm-bindgen bindings for the AniMate runtime.
//!
//! Phase 1, milestone 2: exposes [`Player`], which plays a file on a WebGL2
//! canvas. The real runtime API (shared engine and scheduler) arrives in
//! milestone 4.

// The bindings only make sense in the browser; on native targets (for
// `cargo test --workspace`) this crate compiles to nothing.
#![cfg(target_arch = "wasm32")]

mod player;

pub use player::Player;
