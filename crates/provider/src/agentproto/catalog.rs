//! ACP agents Lumen can drive, and the user's own additions.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::acp::AcpAgent;
use super::acp_quirks;

/// One built-in ACP agent: how its CLI is started in ACP mode.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AcpSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub command: &'static str,
    pub args: &'static [&'static str],
}

/// Agents whose CLIs speak ACP on stdio, with the arguments that switch them into that mode.
pub(crate) const BUILTIN: &[AcpSpec] = &[
    AcpSpec {
        id: "omp",
        label: "OMP",
        command: "omp",
        args: &["acp"],
    },
    AcpSpec {
        id: "opencode",
        label: "OpenCode",
        command: "opencode",
        args: &["acp"],
    },
    AcpSpec {
        id: "gemini",
        label: "Gemini CLI",
        command: "gemini",
        args: &["--acp"],
    },
    AcpSpec {
        id: "goose",
        label: "Goose",
        command: "goose",
        args: &["acp"],
    },
    AcpSpec {
        id: "kimi",
        label: "Kimi Code",
        command: "kimi",
        args: &["acp"],
    },
    AcpSpec {
        id: "qwen",
        label: "Qwen Code",
        command: "qwen",
        args: &["--acp"],
    },
    AcpSpec {
        id: "copilot",
        label: "GitHub Copilot",
        command: "copilot",
        args: &["--acp"],
    },
    AcpSpec {
        id: "cursor",
        label: "Cursor Agent",
        command: "cursor-agent",
        args: &["--disable-auto-update", "acp"],
    },
    AcpSpec {
        id: "auggie",
        label: "Auggie",
        command: "auggie",
        args: &["--acp"],
    },
    AcpSpec {
        id: "cline",
        label: "Cline",
        command: "cline",
        args: &["--acp"],
    },
    AcpSpec {
        id: "codebuddy",
        label: "CodeBuddy",
        command: "codebuddy",
        args: &["--acp"],
    },
    AcpSpec {
        id: "kilo",
        label: "Kilo",
        command: "kilo",
        args: &["acp"],
    },
    AcpSpec {
        id: "mimo",
        label: "MiMo",
        command: "mimo",
        args: &["acp"],
    },
    AcpSpec {
        id: "hermes",
        label: "Hermes",
        command: "hermes",
        args: &["acp"],
    },
    AcpSpec {
        id: "devin",
        label: "Devin",
        command: "devin",
        args: &["acp", "--process-model", "in-process"],
    },
    AcpSpec {
        id: "droid",
        label: "Droid",
        command: "droid",
        args: &["exec", "--output-format", "acp"],
    },
    AcpSpec {
        id: "grok",
        label: "Grok",
        command: "grok",
        args: &["agent", "stdio"],
    },
    AcpSpec {
        id: "antigravity",
        label: "Antigravity",
        command: "agy",
        args: &["acp"],
    },
    AcpSpec {
        id: "qoder-cn",
        label: "Qoder CN",
        command: "qoderclicn",
        args: &["--acp"],
    },
];

/// Provider id of an ACP agent (`acp-omp`).
pub(crate) fn provider_id(id: &str) -> String {
    format!("acp-{id}")
}

/// A user-defined ACP agent from `acp_agents.json`.
#[derive(Clone, Deserialize)]
pub(crate) struct CustomAgent {
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
}

impl std::fmt::Debug for CustomAgent {
    /// `env` may hold API keys: only the names are printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomAgent")
            .field("id", &self.id)
            .field("command", &self.command)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// Longest custom agent list read from disk.
const MAX_CUSTOM: usize = 32;
const MAX_FILE_BYTES: u64 = 256 * 1024;

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Parse the custom agent file: a JSON array of `{id, label?, command, args?, env?}`. Entries with
/// an unsafe id or an empty command are skipped; ids that shadow a built-in replace it.
pub(crate) fn parse_custom(text: &str) -> Vec<CustomAgent> {
    let Ok(list) = serde_json::from_str::<Vec<CustomAgent>>(text) else {
        return Vec::new();
    };
    list.into_iter()
        .filter(|agent| valid_id(&agent.id) && !agent.command.trim().is_empty())
        .take(MAX_CUSTOM)
        .collect()
}

/// `<data dir>/acp_agents.json`, when present and small enough.
pub(crate) fn load_custom(data_dir: &Path) -> Vec<CustomAgent> {
    let path = data_dir.join("acp_agents.json");
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES => {
            std::fs::read_to_string(&path)
                .map(|text| parse_custom(&text))
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// A resolved agent ready to run, with the model-list label.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedAgent {
    pub provider: String,
    pub label: String,
    /// `None` when the executable was not found.
    pub agent: Option<AcpAgent>,
    pub command: String,
}

/// Resolve built-ins and custom agents. `find` locates an executable by name or path.
pub(crate) fn resolve(
    custom: &[CustomAgent],
    find: &dyn Fn(&str) -> Option<PathBuf>,
) -> Vec<ResolvedAgent> {
    let mut out: Vec<ResolvedAgent> = Vec::new();
    for spec in BUILTIN {
        if custom.iter().any(|c| c.id == spec.id) {
            continue;
        }
        out.push(ResolvedAgent {
            provider: provider_id(spec.id),
            label: spec.label.to_string(),
            agent: find(spec.command).map(|command| AcpAgent {
                label: spec.label.to_string(),
                command,
                args: spec.args.iter().map(|a| (*a).to_string()).collect(),
                env: Vec::new(),
                quirks: acp_quirks::for_agent(spec.id),
            }),
            command: spec.command.to_string(),
        });
    }
    for entry in custom {
        let label = if entry.label.trim().is_empty() {
            entry.id.clone()
        } else {
            entry.label.trim().to_string()
        };
        out.push(ResolvedAgent {
            provider: provider_id(&entry.id),
            label: label.clone(),
            agent: find(&entry.command).map(|command| AcpAgent {
                label,
                command,
                args: entry.args.clone(),
                env: entry
                    .env
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
                quirks: acp_quirks::for_agent(&entry.id),
            }),
            command: entry.command.clone(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_ids_and_commands_are_unique_and_safe() {
        let mut ids: Vec<_> = BUILTIN.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), BUILTIN.len());
        assert!(
            BUILTIN
                .iter()
                .all(|s| valid_id(s.id) && !s.command.is_empty())
        );
    }

    #[test]
    fn custom_file_filters_bad_entries_and_overrides_builtins() {
        let custom = parse_custom(
            r#"[{"id":"omp","label":"My OMP","command":"/opt/omp","args":["acp","--x"]},
                {"id":"Bad Id","command":"x"},
                {"id":"empty","command":"  "},
                {"id":"mine","command":"mine-agent","env":{"K":"v"}}]"#,
        );
        assert_eq!(custom.len(), 2);
        let resolved = resolve(&custom, &|name| Some(PathBuf::from(format!("/bin/{name}"))));
        assert_eq!(
            resolved.iter().filter(|a| a.provider == "acp-omp").count(),
            1
        );
        let omp = resolved.iter().find(|a| a.provider == "acp-omp").unwrap();
        assert_eq!(omp.label, "My OMP");
        assert_eq!(omp.agent.as_ref().unwrap().args, ["acp", "--x"]);
        let mine = resolved.iter().find(|a| a.provider == "acp-mine").unwrap();
        assert_eq!(
            mine.agent.as_ref().unwrap().env,
            [("K".to_string(), "v".to_string())]
        );
        assert!(parse_custom("not json").is_empty());
    }

    #[test]
    fn missing_executable_keeps_the_entry_unavailable() {
        let resolved = resolve(&[], &|_| None);
        assert!(resolved.iter().all(|a| a.agent.is_none()));
        assert_eq!(resolved.len(), BUILTIN.len());
    }
}
