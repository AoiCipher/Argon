mod backend;
pub mod camera;
pub(crate) mod discovery;
pub mod ep;
pub(crate) mod face;
pub(crate) mod jitter;
pub mod landmarker;
pub(crate) mod matching;
pub(crate) mod model_files;
pub mod runtime;
pub mod service;
pub mod source;
mod timing;

pub(crate) use backend::{ModelSlot, camera_service};
pub use backend::test_ep;
pub use service::CameraFrame;

#[cfg(test)]
mod tests;
