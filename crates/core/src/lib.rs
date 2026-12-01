//! AniMate core: file loading, scene graph, transforms, keyframes and easing.
//!
//! This crate must never depend on the DOM or any browser API, so it can be
//! compiled for native platforms later.
//!
//! - [`load_json`] validates a file and builds one shared, immutable
//!   [`Artboard`] template per artboard.
//! - [`Instance`] holds the mutable state of one playing copy: current property
//!   values, world transforms and playback.

mod animation;
mod artboard;
mod color;
mod easing;
mod fit;
mod instance;
mod load;
mod math;

pub use animation::{Animation, Target, Track, TrackValues, Value};
pub use artboard::*;
pub use color::Color;
pub use easing::{CubicBezier, Ease};
pub use fit::{Alignment, Fit, fit_transform};
pub use instance::{Instance, PlaybackEvent};
pub use load::{Document, LoadError, MAX_CLIP_DEPTH, load, load_json};
pub use math::Mat2D;
