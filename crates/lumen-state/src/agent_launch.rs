//! External agent catalog: launching installed CLI agents (Claude, Codex, Gemini, ...) in a
//! terminal tab, per-agent launch settings, install hints, command-failure cards and resumable
//! Claude/Codex sessions for the workspace.
//!
//! Detection and session scanning run on workers ([`Job`]) and are applied from `tick`; the UI
//! thread only reads the stored rows and spawns the chosen CLI through
//! [`State::open_terminal_program`].

mod types;
pub(crate) use types::AgentLaunchState;
use types::*;
pub use types::{AgentCli, AgentFailure, AgentField};
mod plan_env;
pub(crate) use plan_env::parse_env;
use plan_env::*;
mod catalog_actions;
mod sessions;
mod state;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::{Lines, TextField};
use lumen_input::{Chord, ChordKey, KeyInput};
use serde::{Deserialize, Serialize};

use crate::AgentPermission;
use crate::State;
use crate::agent_hibernate::{AgentLaunchRecord, HibernateState};
use crate::agent_launch_plan::{LaunchChoices, PostStartRun, permission_of};
use crate::composer_field::field::edit_field_key;
use crate::status::StatusMessage;
use crate::types::PickerKind;
use crate::util::split_tokens;
use lumen_agent_history::workspace_sessions::{AgentSessionEntry, discover_agent_sessions};
use lumen_agents::AgentSpec;
use lumen_agents::cli_status::{AgentCliStatus, detect_clis};
use lumen_agents::failure::{FailureAction, FailureKind};
use lumen_common::host::home_dir;

/// File in the data directory that keeps per-agent launch settings.
pub const AGENT_CATALOG_FILE: &str = "agent_catalog.json";
/// Larger files are treated as damaged.
const MAX_FILE_BYTES: u64 = 128 * 1024;
/// Longest text stored in one settings field.
const MAX_FIELD_CHARS: usize = 4_000;
/// Longest model id stored for an external agent.
const MAX_MODEL_CHARS: usize = 120;
/// Last non-empty terminal lines shown on a failed launch card.
const FAILURE_TAIL_LINES: usize = 3;
/// A non-zero exit inside this window is a quick failure and raises a card.
pub const QUICK_FAILURE_WINDOW: Duration = Duration::from_secs(10);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_parsing_accepts_pairs_and_rejects_malformed_lines() {
        let parsed = parse_env(" A=1\n\nB = two words \nC=").expect("valid env");
        assert_eq!(
            parsed,
            vec![
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "two words".to_owned()),
                ("C".to_owned(), String::new()),
            ]
        );
        assert!(parse_env("NO_EQUALS").is_err());
        assert!(parse_env("1BAD=x").is_err());
        assert!(parse_env("BAD-NAME=x").is_err());
        assert!(parse_env("X=bad\0value").is_err());
    }

    #[test]
    fn shell_metacharacters_stay_inside_single_argv_tokens() {
        let args = split_tokens("--flag $(touch pwned) 'a; rm -rf /' ;");
        assert_eq!(args, ["--flag", "$(touch", "pwned)", "a; rm -rf /", ";"]);
        assert_eq!(
            format_command("claude", &["a'; rm -rf /; echo '".into()]),
            "claude 'a'\\''; rm -rf /; echo '\\'''"
        );
    }
}
