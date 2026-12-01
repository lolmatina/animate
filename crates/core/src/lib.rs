//! AniMate core: scene graph, transforms, keyframes, easing and state machines.
//!
//! This crate must never depend on the DOM or any browser API, so it can be
//! compiled for native platforms later.
//!
//! Phase 0 only contains the math primitives the prototype needs.

mod color;
mod math;

pub use color::Color;
pub use math::Mat2D;
