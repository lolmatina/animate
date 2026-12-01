//! wasm-bindgen bindings for the AniMate runtime.
//!
//! Phase 0 exposes only [`Prototype`], an animated rectangle that proves the
//! Rust -> WASM -> JS -> WebGL2 chain. The real runtime API arrives in phase 1.

// The bindings only make sense in the browser; on native targets (for
// `cargo test --workspace`) this crate compiles to nothing.
#![cfg(target_arch = "wasm32")]

mod prototype;

pub use prototype::Prototype;
