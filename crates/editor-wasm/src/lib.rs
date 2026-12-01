//! wasm-bindgen bindings for the AniMate editor.
//!
//! Empty in phase 0. Implemented in phase 2.

use wasm_bindgen::prelude::*;

/// Version of the editor engine.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
