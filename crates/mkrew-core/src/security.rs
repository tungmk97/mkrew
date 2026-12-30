//! Pure rules of the security scan (SPEC §20Q): what the scanners' output means. No I/O.
//!
//! Scanner output holds source text in many fields. The types here name only the fields that are
//! kept, so the rest is dropped while reading.

pub mod close;
pub mod finding;
pub mod impact;
pub mod osv;
pub mod parse;
pub mod prompt;
pub mod severity;
pub mod version;
