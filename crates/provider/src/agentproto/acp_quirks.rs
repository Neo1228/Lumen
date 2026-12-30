//! Per-agent ACP differences.
//!
//! ACP leaves room for each agent to behave its own way: how full access is granted (a flag or a
//! session option), which sign-in method to use, environment that keeps the agent from updating
//! itself under a running chat. They are listed here, one record per agent, read from the
//! agents' own launch behaviour.

use serde_json::Value;

use crate::types::HarnessMode;

/// How the sign-in method is chosen from those the agent advertises.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AuthChoice {
    /// The first advertised method.
    #[default]
    First,
    /// An API key from the environment when its method is offered, else the cached login, else
    /// nothing (a chat never opens an interactive sign-in).
    KeyThenCached {
        key_env: &'static str,
        key_method: &'static str,
        cached_method: &'static str,
    },
}

impl AuthChoice {
    /// The method to authenticate with, or `None` when the agent must sign in some other way.
    pub(crate) fn pick(
        self,
        advertised: &[String],
        env_set: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        match self {
            Self::First => advertised.first().cloned(),
            Self::KeyThenCached {
                key_env,
                key_method,
                cached_method,
            } => {
                let offered = |wanted: &str| advertised.iter().any(|m| m == wanted);
                if env_set(key_env) && offered(key_method) {
                    Some(key_method.to_owned())
                } else if offered(cached_method) {
                    Some(cached_method.to_owned())
                } else {
                    None
                }
            }
        }
    }
}

/// A permission level the agent keeps in a session option (`category: mode`) rather than a
/// session mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PermissionConfig {
    /// Value for "ask before acting".
    pub ask: &'static str,
    /// Value for "never ask"; `None` when full access is granted at launch instead.
    pub full: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Quirks {
    /// Environment every launch sets.
    pub env: &'static [(&'static str, &'static str)],
    /// Arguments added in full-access mode, with the index of the base arguments they go before.
    pub full_access_args: &'static [&'static str],
    pub full_access_at: usize,
    pub auth: AuthChoice,
    pub permission: Option<PermissionConfig>,
    /// `usage` on a prompt's answer is the session's running total, not the turn's.
    pub cumulative_usage: bool,
}

impl Quirks {
    pub(crate) const NONE: Self = Self {
        env: &[],
        full_access_args: &[],
        full_access_at: 0,
        auth: AuthChoice::First,
        permission: None,
        cumulative_usage: false,
    };

    /// `base` with the full-access arguments inserted when the turn runs in full access.
    pub(crate) fn args_for(&self, base: &[String], mode: HarnessMode) -> Vec<String> {
        let mut args = base.to_vec();
        if mode == HarnessMode::Full && !self.full_access_args.is_empty() {
            let at = self.full_access_at.min(args.len());
            for (offset, extra) in self.full_access_args.iter().enumerate() {
                args.insert(at + offset, (*extra).to_owned());
            }
        }
        args
    }
}

/// The quirks of built-in agent `id`.
pub(crate) fn for_agent(id: &str) -> Quirks {
    match id {
        // `grok agent [--always-approve] stdio`; prefers an xAI key, then the cached login.
        "grok" => Quirks {
            full_access_args: &["--always-approve"],
            full_access_at: 1,
            auth: AuthChoice::KeyThenCached {
                key_env: "XAI_API_KEY",
                key_method: "xai.api_key",
                cached_method: "cached_token",
            },
            ..Quirks::NONE
        },
        // opencode answers ACP questions only from 2.x: tell 1.x not to ask any.
        "opencode" => Quirks {
            env: &[
                ("OPENCODE_CLIENT", "acp"),
                ("OPENCODE_ENABLE_QUESTION_TOOL", "false"),
            ],
            ..Quirks::NONE
        },
        // Droid has no bypass flag: its autonomy level is a session option, and its updater
        // must not replace the binary under a running chat.
        "droid" => Quirks {
            env: &[
                ("DROID_DISABLE_AUTO_UPDATE", "true"),
                ("FACTORY_DROID_AUTO_UPDATE_ENABLED", "false"),
            ],
            permission: Some(PermissionConfig {
                ask: "normal",
                full: Some("auto-high"),
            }),
            ..Quirks::NONE
        },
        // `agy acp [--dangerously-skip-permissions]`; no self-update behind a running chat.
        "antigravity" => Quirks {
            env: &[("AGY_CLI_DISABLE_AUTO_UPDATE", "true")],
            full_access_args: &["--dangerously-skip-permissions"],
            full_access_at: 1,
            ..Quirks::NONE
        },
        // Its ACP server adds up `usage` over the session (ACP issue 1860).
        "copilot" => Quirks {
            cumulative_usage: true,
            ..Quirks::NONE
        },
        _ => Quirks::NONE,
    }
}

/// The `mode` select among a session's config options: its id and the values it offers.
pub(crate) fn mode_option(options: &Value) -> Option<(String, Vec<String>, Option<String>)> {
    options.as_array()?.iter().find_map(|option| {
        if option.get("category").and_then(Value::as_str) != Some("mode") {
            return None;
        }
        if option
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t != "select")
        {
            return None;
        }
        let id = option.get("id").and_then(Value::as_str)?.to_owned();
        let mut values = Vec::new();
        for entry in option.get("options").and_then(Value::as_array)? {
            // Options are flat or grouped: `{value}` or `{group, options: [{value}]}`.
            if let Some(value) = entry.get("value").and_then(Value::as_str) {
                values.push(value.to_owned());
            } else if let Some(group) = entry.get("options").and_then(Value::as_array) {
                values.extend(
                    group
                        .iter()
                        .filter_map(|v| v.get("value").and_then(Value::as_str))
                        .map(str::to_owned),
                );
            }
        }
        let current = option
            .get("currentValue")
            .and_then(Value::as_str)
            .map(str::to_owned);
        Some((id, values, current))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn methods(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn grok_gets_its_flag_between_agent_and_stdio_only_in_full_access() {
        let base = methods(&["agent", "stdio"]);
        let quirks = for_agent("grok");
        assert_eq!(quirks.args_for(&base, HarnessMode::Build), base);
        assert_eq!(quirks.args_for(&base, HarnessMode::Plan), base);
        assert_eq!(
            quirks.args_for(&base, HarnessMode::Full),
            methods(&["agent", "--always-approve", "stdio"])
        );
    }

    #[test]
    fn antigravity_skips_permissions_after_acp_in_full_access() {
        let base = methods(&["acp"]);
        assert_eq!(
            for_agent("antigravity").args_for(&base, HarnessMode::Full),
            methods(&["acp", "--dangerously-skip-permissions"])
        );
    }

    #[test]
    fn grok_prefers_the_key_then_the_cached_login_and_never_the_interactive_one() {
        let choice = for_agent("grok").auth;
        let offered = methods(&["xai.api_key", "cached_token", "oauth"]);
        assert_eq!(
            choice
                .pick(&offered, &|name| name == "XAI_API_KEY")
                .as_deref(),
            Some("xai.api_key")
        );
        assert_eq!(
            choice.pick(&offered, &|_| false).as_deref(),
            Some("cached_token")
        );
        assert_eq!(choice.pick(&methods(&["oauth"]), &|_| true), None);
        // The key's method is not offered: fall back to the cached login.
        assert_eq!(
            choice
                .pick(&methods(&["cached_token"]), &|_| true)
                .as_deref(),
            Some("cached_token")
        );
        assert_eq!(
            AuthChoice::First.pick(&offered, &|_| false).as_deref(),
            Some("xai.api_key")
        );
    }

    #[test]
    fn droid_and_opencode_set_their_environment() {
        assert!(
            for_agent("droid")
                .env
                .contains(&("DROID_DISABLE_AUTO_UPDATE", "true"))
        );
        assert!(
            for_agent("opencode")
                .env
                .contains(&("OPENCODE_ENABLE_QUESTION_TOOL", "false"))
        );
        assert_eq!(for_agent("omp"), Quirks::NONE);
    }

    #[test]
    fn the_mode_option_is_found_by_category_whatever_its_id() {
        let options = json!([
            {"id": "model", "category": "model", "type": "select", "currentValue": "a", "options": []},
            {"id": "autonomy", "category": "mode", "type": "select", "currentValue": "normal",
             "options": [{"value": "normal", "name": "Normal"}, {"group": "auto", "options": [{"value": "auto-high"}]}]}
        ]);
        let (id, values, current) = mode_option(&options).expect("mode option");
        assert_eq!(id, "autonomy");
        assert_eq!(values, ["normal", "auto-high"]);
        assert_eq!(current.as_deref(), Some("normal"));
        assert!(mode_option(&json!([])).is_none());
    }
}
