//! Agent Review: what recent agent sessions say about how the agents are used (spec
//! docs/superpowers/specs/2026-12-26-agent-review-design.md).
//!
//! Pure: the caller finds the transcripts, reads their lines and knows the clock. Nothing here
//! keeps transcript text: facts hold counts, times, turn numbers and file names.

pub mod compare;
pub mod excerpts;
pub mod facts;
pub mod phrases;
pub mod rules;
pub mod shell;
pub mod suggest;

/// Part of the cache key of stored facts: raise it when a rule that fills them changes.
pub const RULES_VERSION: u32 = 2;
