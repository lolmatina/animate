//! wasm-bindgen bindings for the AniMate runtime.
//!
//! Exposes one [`Engine`] per page: loaded files, instances (one canvas and
//! renderer each) and a `tick` that advances and renders every active
//! instance. `@ani-mate/runtime` wraps it in the public JS API and the shared
//! scheduler.

// The bindings only make sense in the browser; on native targets (for
// `cargo test --workspace`) this crate compiles to nothing.
#![cfg(target_arch = "wasm32")]

mod engine;

pub use engine::Engine;
