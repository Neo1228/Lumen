//! Provider profiles as the Accounts pane shows them.

use super::*;

/// The providers a profile can configure, with the name shown for each.
pub const PROFILE_PROVIDERS: [(&str, &str); 5] = [
    ("opengateway", "OpenGateway"),
    ("openai", "OpenAI-compatible"),
    ("anthropic", "Anthropic"),
    ("gemini", "Gemini"),
    ("ollama", "Ollama"),
];

/// The profile provider that configures model provider `id` (the native agent uses the
/// gateway's key); `None` for agents that sign in by themselves.
#[must_use]
pub fn profile_provider_for(id: &str) -> Option<&'static str> {
    let (profile, _) = lumen_provider::provider_traits(id).profile?;
    PROFILE_PROVIDERS
        .iter()
        .map(|(provider, _)| *provider)
        .find(|provider| *provider == profile)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountModel {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// One provider profile as stored in the config file. API keys are only shown as a count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub provider: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base_url: String,
    #[serde(default)]
    pub api_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_model: String,
    #[serde(default)]
    pub models: Vec<AccountModel>,
}

impl AccountProfile {
    pub fn key_count(&self) -> usize {
        self.api_keys.len()
    }

    /// Host shown in the UI (scheme and path dropped; never the keys).
    pub fn base_host(&self) -> String {
        let without_scheme = self
            .base_url
            .split_once("://")
            .map_or(self.base_url.as_str(), |(_, rest)| rest);
        without_scheme
            .split('/')
            .next()
            .filter(|host| !host.is_empty())
            .unwrap_or("default endpoint")
            .to_owned()
    }

    pub fn default_model_label(&self) -> String {
        if self.default_model.is_empty() {
            "none".to_owned()
        } else {
            self.default_model.clone()
        }
    }

    pub(super) fn provider_id(&self) -> &str {
        if self.provider.trim().is_empty() {
            "opengateway"
        } else {
            self.provider.as_str()
        }
    }
}

/// One row the Accounts pane and the model picker draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub base_host: String,
    pub default_model: String,
    pub keys: usize,
    pub active: bool,
}

/// A rate-limit or quota event found in the transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitNote {
    pub kind: &'static str,
    pub text: String,
    pub session: String,
    pub since: u64,
}

#[derive(Debug, Default)]
pub(crate) struct AccountsState {
    pub(super) loaded: bool,
    pub(crate) active: String,
    pub(crate) profiles: Vec<AccountProfile>,
    pub(crate) editing: Option<String>,
    pub(crate) last_note: String,
    /// Which provider the form configures (`""` = OpenGateway).
    pub(super) form_provider: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list and its order must stay the provider table's `profile` column.
    #[test]
    fn profile_providers_match_the_provider_table() {
        for (id, name) in PROFILE_PROVIDERS {
            assert_eq!(
                lumen_provider::provider_traits(id).profile,
                Some((id, name)),
                "{id}"
            );
        }
        assert_eq!(profile_provider_for("lumen-native"), Some("opengateway"));
        assert_eq!(profile_provider_for("codex-cli"), None);
    }
}
