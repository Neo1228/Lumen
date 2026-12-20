//! The catalog of agent CLIs Lumen can launch in a terminal tab, and their detection on PATH.
//!
//! The catalog itself (47 launch modes) lives in `lumen-agents`; this module adapts its
//! detection result to the row status the launcher and Settings read. Detection runs on a worker
//! (see [`crate::agent_launch`]) and is bounded to three probe threads.

use std::time::Duration;

#[cfg(test)]
use lumen_agents::Platform;
#[cfg(test)]
use lumen_agents::detect::detect_all;
use lumen_agents::detect::{Detected, Search, detect_specs};

pub use lumen_agents::{AGENTS as AGENT_CLIS, AgentSpec as AgentCliSpec};

/// How long one `--version` probe may run.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// The spec for `id` (current or an id an earlier version stored), if the catalog knows it.
pub fn agent_spec(id: &str) -> Option<&'static AgentCliSpec> {
    lumen_agents::spec(id)
}

/// What detection found for one agent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AgentCliStatus {
    /// Not probed yet (the first check is still running).
    #[default]
    Checking,
    /// Not on PATH.
    Missing,
    /// The launch mode is not offered on this platform.
    Unsupported,
    /// Found on PATH; `version` is `None` when `--version` failed or printed nothing readable.
    Installed {
        path: String,
        version: Option<String>,
    },
}

impl AgentCliStatus {
    pub const fn installed(&self) -> bool {
        matches!(self, Self::Installed { .. })
    }

    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Installed { path, .. } => Some(path),
            Self::Checking | Self::Missing | Self::Unsupported => None,
        }
    }

    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Installed { version, .. } => version.as_deref(),
            Self::Checking | Self::Missing | Self::Unsupported => None,
        }
    }
}

fn to_status(found: Detected) -> AgentCliStatus {
    match found {
        Detected::Checking => AgentCliStatus::Checking,
        Detected::Missing => AgentCliStatus::Missing,
        Detected::Unsupported => AgentCliStatus::Unsupported,
        Detected::Installed { path, version, .. } => AgentCliStatus::Installed {
            path: path.to_string_lossy().into_owned(),
            version,
        },
    }
}

/// Detect every catalog agent against `path_var` and `extra` folders. Missing agents are
/// `Missing`; found ones run `--version` on at most three workers.
#[cfg(test)]
pub(crate) fn detect_clis_in(
    path_var: &str,
    extra: &[std::path::PathBuf],
    timeout: Duration,
) -> Vec<AgentCliStatus> {
    let search = Search {
        path_var: path_var.to_owned(),
        extra: extra.to_vec(),
        platform: Platform::current(),
    };
    detect_all(&search, timeout)
        .into_iter()
        .map(to_status)
        .collect()
}

/// Detect `specs` against the process PATH, the login shell's PATH and the usual install
/// folders; each status comes back with the id it belongs to.
pub(crate) fn detect_clis(specs: &[&'static AgentCliSpec]) -> Vec<(&'static str, AgentCliStatus)> {
    let home = crate::util::home_dir();
    let search = Search::from_environment(home.as_deref());
    detect_specs(specs, &search, PROBE_TIMEOUT)
        .into_iter()
        .zip(specs)
        .map(|(found, spec)| (spec.id, to_status(found)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lists_every_reference_launch_mode() {
        assert_eq!(AGENT_CLIS.len(), 47);
        assert_eq!(AGENT_CLIS[0].id, "claude");
        for spec in AGENT_CLIS {
            assert!(agent_spec(spec.id).is_some());
            assert!(spec.homepage.starts_with("https://"));
        }
        assert!(agent_spec("no-such-agent").is_none());
        // Ids an earlier version saved still resolve.
        assert_eq!(agent_spec("cursor-agent").map(|s| s.id), Some("cursor"));
    }

    #[cfg(unix)]
    #[test]
    fn detection_finds_scripts_on_path_and_reads_their_version() {
        use std::os::unix::fs::PermissionsExt;
        let dir = lumen_core::testutil::temp_dir("lumen-agent-detect");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).expect("temp bin");
        for (name, body) in [
            ("claude", "#!/bin/sh\necho '2.1.4 (Claude Code)'\n"),
            ("codex", "#!/bin/sh\necho 'codex-cli 0.50.2'\n"),
            ("aider", "#!/bin/sh\nexit 2\n"),
        ] {
            let path = bin.join(name);
            std::fs::write(&path, body).expect("write script");
            let mut perms = std::fs::metadata(&path).expect("meta").permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&path, perms).expect("chmod");
        }
        let found = detect_clis_in(&bin.to_string_lossy(), &[], Duration::from_secs(60));
        assert_eq!(
            found[0],
            AgentCliStatus::Installed {
                path: bin.join("claude").to_string_lossy().into_owned(),
                version: Some("2.1.4".into()),
            }
        );
        assert_eq!(found[1].version(), Some("0.50.2"));
        // Found on PATH but --version failed: installed, unknown version.
        assert!(found[7].installed());
        assert_eq!(found[7].version(), None);
        // Not on PATH at all.
        assert_eq!(found[2], AgentCliStatus::Missing);
    }
}
