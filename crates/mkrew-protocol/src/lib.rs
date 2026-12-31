//! Mkrew IPC protocol (SPEC §7): the frame codec shared by daemon, CLI and UI, and the
//! JSON message types carried in `0x01` frames.
//!
//! No async runtime here: the codec works on byte slices so any transport can drive it.

pub mod agent_review;
pub mod db;
pub mod e2e;
pub mod files;
pub mod forge;
pub mod frame;
pub mod meeting;
pub mod message;
pub mod paint;
pub mod schedule;
pub mod security;

pub use db::*;
pub use e2e::*;
pub use files::*;
pub use forge::*;
pub use frame::{Frame, FrameDecoder, KIND_JSON, KIND_OUTPUT, MAX_FRAME_LEN, encode};
pub use meeting::*;
pub use message::*;
pub use schedule::*;

/// Bumped on any incompatible change; `hello` with another value gets `version_mismatch`.
/// 79: `security.fix`. 81: `security.scan` takes categories. 82: the pull requests UI
/// (`forge.viewing`; `head` in `forge.diff` and `forge.set_viewed`; `target` in `forge.merge`;
/// the port of a remote).
pub const PROTOCOL_VERSION: u32 = 82;

/// Errors from encoding or decoding frames.
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("frame of {0} bytes exceeds the {MAX_FRAME_LEN} byte limit")]
    FrameTooLarge(usize),
    #[error("empty frame (no kind byte)")]
    EmptyFrame,
    #[error("unknown frame kind 0x{0:02x}")]
    UnknownKind(u8),
    #[error("output frame of {0} bytes is shorter than the 16-byte session id")]
    TruncatedOutput(usize),
    #[error("invalid JSON message: {0}")]
    Json(#[from] serde_json::Error),
}
