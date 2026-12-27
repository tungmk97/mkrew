//! Mkrew core: models, agent profile parsing and the session state machine.
//!
//! No async runtime, GPUI or SQLite here (SPEC §4); the only I/O is reading profile and
//! settings files and the prompt library, plus seeding it (and looking up the platform
//! directories in [`paths`] and programs on `PATH` in [`lookup`] (with the login shell's `PATH`
//! on macOS, [`login_path`])), and the one-shot calls to the
//! `tailscale` CLI in [`tailscale`], shared by `mk web`, the daemon and the UI, and reading the
//! skill, command and prompt files of an agent CLI in [`slash`].

pub mod agent_review;
pub mod conflict;
pub mod db;
pub mod e2e;
pub mod forge;
pub mod git;
pub mod hook;
pub mod jira;
pub mod link;
pub mod log_tail;
pub mod login_path;
pub mod lookup;
pub mod meeting;
pub mod notes;
pub mod paths;
pub mod plan;
pub mod profile;
pub mod prompt;
pub mod review;
pub mod run;
pub mod schedule;
pub mod security;
pub mod settings;
pub mod settings_fields;
pub mod slash;
pub mod state;
pub mod tailscale;
pub mod task;
pub mod thread;
pub mod tsp;
pub mod turn;
pub mod usage;
pub mod viewed;

pub use hook::HookAgent;
pub use paths::Paths;
pub use profile::{
    AgentProfile, ProfileError, ProfileKind, ProfileSet, PromptMode, SlashAdd, SlashOverrides,
    StateConfig, StateMode, UsageConfig, UsageFormat, infer_cli, load_dir, parse_profile,
};
pub use settings::{Settings, SettingsError};
pub use state::{HookEvent, SendQueue, StateMachine, can_deliver};
