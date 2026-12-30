//! Reading saved preferences: invalid fields fall back and old agent ids are renamed.

use super::*;

impl PanePrefs {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut prefs: Self = match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => {
                if serde_json::from_str::<Self>(&text).is_err() {
                    lumen_core::fsutil::preserve_corrupt(&path);
                }
                Self::parse(&text).unwrap_or_default()
            }
            Err(_) => Self::default(),
        };
        prefs.file = lumen_core::fsutil::SharedFile::read(&path, &prefs);
        prefs.apply_runtime(dir);
        prefs
    }

    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut prefs: Self = serde_json::from_str(text)
            .unwrap_or_else(|_| Self::from_json_keeping_valid_fields(text));
        prefs.migrate_agent_ids();
        Some(prefs)
    }

    /// Rebuild the prefs from a file that does not parse as a whole: every field that is valid on
    /// its own is kept, so one bad value does not reset the other ~70 settings.
    pub(super) fn from_json_keeping_valid_fields(text: &str) -> Self {
        let Ok(serde_json::Value::Object(file)) = serde_json::from_str::<serde_json::Value>(text)
        else {
            return Self::default();
        };
        let Ok(serde_json::Value::Object(mut merged)) = serde_json::to_value(Self::default())
        else {
            return Self::default();
        };
        for (key, value) in file {
            let Some(slot) = merged.get_mut(&key) else {
                continue;
            };
            let previous = std::mem::replace(slot, value);
            let broken =
                serde_json::from_value::<Self>(serde_json::Value::Object(merged.clone())).is_err();
            if let (true, Some(slot)) = (broken, merged.get_mut(&key)) {
                *slot = previous;
            }
        }
        serde_json::from_value(serde_json::Value::Object(merged)).unwrap_or_default()
    }

    /// Map agent ids an earlier version saved (`cursor-agent`) to the catalog's current ids.
    pub(super) fn migrate_agent_ids(&mut self) {
        let canon = |id: &str| lumen_agents::canonical_id(id).to_owned();
        self.default_agent = canon(&self.default_agent);
        self.disabled_agents = self.disabled_agents.iter().map(|id| canon(id)).collect();
        self.permission_overrides = std::mem::take(&mut self.permission_overrides)
            .into_iter()
            .map(|(id, mode)| (canon(&id), mode))
            .collect();
        self.agent_surfaces = std::mem::take(&mut self.agent_surfaces)
            .into_iter()
            .map(|(id, surface)| (canon(&id), surface))
            .collect();
    }
}
