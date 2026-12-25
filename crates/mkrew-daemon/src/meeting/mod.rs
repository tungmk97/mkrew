//! Live meetings (ADR 0132): capture, provider streams, segments.

pub mod audio;
pub mod hub;
pub mod live;
pub mod recorder;
pub mod stream;
pub mod summary;
#[cfg(windows)]
mod windows;
