//! What tests change about a discovered registry. Not compiled into release builds.

use std::path::PathBuf;

use super::ProviderRegistry;
use crate::types::ModelSpec;

impl ProviderRegistry {
    /// Drop models a test does not want the machine it runs on to offer.
    pub fn retain_models(&mut self, keep: impl FnMut(&ModelSpec) -> bool) {
        self.models.retain(keep);
    }

    /// Leave a refresh only the Claude CLI at `path` to ask, and nothing of the machine it runs on.
    pub fn ask_only_claude_at(&mut self, path: PathBuf) {
        self.claude_path = Some(path);
        self.codex_path = None;
        self.openai.keys.clear();
        self.openai.custom_base = false;
    }
}
