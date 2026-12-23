//! Live meetings (ADR 0129): capture, provider streams, segments.

pub mod audio;
pub mod live;
pub mod stream;
#[cfg(windows)]
mod windows;
