//! Every startup setting lives in settings.toml: parsed once, validated, and
//! reported as warnings.
//!
//! A setting is a *request*, never a fact: anything invalid falls back with a
//! warning naming what was asked, why it was rejected, and what is used instead.

mod parse;
mod plan;
mod types;

pub use types::{CameraSetup, Config, LandmarkerPlan, LandmarkerTarget};

pub(crate) use parse::parse_landmarker;
pub(crate) use plan::resolve_landmarker;

#[cfg(test)]
mod tests;
