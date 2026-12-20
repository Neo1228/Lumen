//! Agent CLI catalog and launch planning.
//!
//! * [`catalog`]: 47 launch modes as `const` data ([`AgentSpec`]).
//! * [`detect`]: PATH detection with aliases, required commands, install folders, `--version`.
//! * [`launch`]: the exact program, argv and environment for a prompt, plus what to type after start.
//! * [`ready`]: when a started TUI accepts pasted text, judged from a screen snapshot.
//! * [`trust`]: opt-in writers that pre-accept each CLI's "trust this folder?" prompt.
//! * [`failure`]: classification of a failed start (not found, auth, trust prompt, crash).
//! * [`maintain`]: install and update commands, shown to the user before they run.
//! * [`release`]: latest-release lookup (npm, GitHub) for the daily update check.
//! * [`sleep`]: which idle agent tabs may hibernate, and how they wake.
//! * [`teams`]: Claude Agent Teams tmux compatibility (parsing, launch env, shim scripts).
//!
//! Everything is pure data or pure functions over explicit inputs (PATH string, home directory,
//! clock), so tests use fake CLIs on a temporary PATH and a temporary HOME.

pub mod catalog;
pub mod detect;
pub mod failure;
mod jsonc;
pub mod launch;
pub mod maintain;
pub mod plugin;
pub mod ready;
pub mod release;
pub mod sleep;
pub mod spec;
pub mod teams;
pub mod trust;

pub use catalog::{AGENTS, canonical_id, index_of, spec};
pub use spec::{
    AgentSpec, InstallCommand, KeyQuirks, Platform, PromptInjection, ReadySignal, ReleaseSource,
    ResumeSpec, TrustKind, UpdateHint,
};
