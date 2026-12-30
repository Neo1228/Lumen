//! Reading and writing the user's MCP config file.

use super::*;

/// A user file larger than this is not edited from Settings.
pub(super) const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The two halves of the user's `mcp.json` plus whatever else the file held.
pub(super) struct UserFile {
    pub(super) root: Map<String, Value>,
}

impl UserFile {
    pub(super) fn section(&self, key: &str) -> Map<String, Value> {
        self.root
            .get(key)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    }

    pub(super) fn set_section(&mut self, key: &str, section: Map<String, Value>) {
        if section.is_empty() && key == DISABLED_KEY {
            self.root.remove(key);
        } else {
            self.root.insert(key.to_owned(), Value::Object(section));
        }
    }
}

/// `entry` (built from the form) on top of the keys of `old` that the form does not edit.
pub(super) fn keep_unowned_keys(old: Option<&Value>, entry: Value) -> Value {
    let (Some(Value::Object(old)), Value::Object(new)) = (old, &entry) else {
        return entry;
    };
    let mut merged = old.clone();
    // A change between a URL and a command also drops what named the old transport.
    if old.contains_key("url") != new.contains_key("url") {
        merged.remove("type");
        merged.remove("transport");
    }
    for owned in ["url", "headers", "command", "args", "env"] {
        merged.remove(owned);
    }
    merged.extend(new.clone());
    Value::Object(merged)
}

impl State {
    /// The user's own MCP file (the one the agent reads from the data directory).
    pub(crate) fn mcp_user_path(&self) -> PathBuf {
        self.host.data_dir.join(lumen_core::paths::MCP_FILE)
    }

    pub(super) fn mcp_read_user(&self) -> Result<UserFile, String> {
        let path = self.mcp_user_path();
        let Ok(meta) = std::fs::metadata(&path) else {
            return Ok(UserFile { root: Map::new() });
        };
        if meta.len() > MAX_FILE_BYTES {
            return Err(lumen_i18n::tr_with(
                "korean.msg.is_too_large_to_edit_here",
                &[("path", &path.display())],
            ));
        }
        let text = std::fs::read_to_string(&path).map_err(|err| {
            lumen_i18n::tr_with(
                "korean.msg.could_not_read",
                &[("path", &path.display()), ("err", &err)],
            )
        })?;
        if text.trim().is_empty() {
            return Ok(UserFile { root: Map::new() });
        }
        let value: Value = serde_json::from_str(&text).map_err(|err| {
            lumen_i18n::tr_with(
                "korean.msg.is_not_valid_json",
                &[("path", &path.display()), ("err", &err)],
            )
        })?;
        let Value::Object(mut root) = value else {
            return Err(lumen_i18n::tr_with(
                "korean.msg.must_be_a_json_object",
                &[("path", &path.display())],
            ));
        };
        if !root.contains_key(ENABLED_KEY) {
            // The bare form `{"name": {..}}`: lift the servers under the wrapper key.
            let disabled = root.remove(DISABLED_KEY);
            let servers = std::mem::take(&mut root);
            root.insert(ENABLED_KEY.to_owned(), Value::Object(servers));
            if let Some(disabled) = disabled {
                root.insert(DISABLED_KEY.to_owned(), disabled);
            }
        }
        Ok(UserFile { root })
    }

    pub(super) fn mcp_write_user(&self, file: &UserFile) -> Result<(), String> {
        let path = self.mcp_user_path();
        let text = serde_json::to_string_pretty(&Value::Object(file.root.clone()))
            .map_err(|err| err.to_string())?;
        std::fs::create_dir_all(&self.host.data_dir).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_private(&path, text).map_err(|err| {
            lumen_i18n::tr_with(
                "korean.msg.could_not_write",
                &[("path", &path.display()), ("err", &err)],
            )
        })
    }

    /// Re-read the user file and the workspace's files for the Settings list.
    pub(crate) fn mcp_reload(&mut self) {
        let mut ui = std::mem::take(&mut self.app.settings_ui.mcp);
        ui.entries.clear();
        ui.file_error = None;
        match self.mcp_read_user() {
            Ok(file) => {
                for (name, value) in file.section(ENABLED_KEY) {
                    ui.entries.push(entry_of(&name, &value, true));
                }
                for (name, value) in file.section(DISABLED_KEY) {
                    ui.entries.push(entry_of(&name, &value, false));
                }
                ui.entries.sort_by(|a, b| a.name.cmp(&b.name));
            }
            Err(err) => ui.file_error = Some(lumen_i18n::error_text::localize(&err)),
        }
        let paths = [
            self.ws
                .cwd
                .join(lumen_core::paths::LUMEN_DIR)
                .join(lumen_core::paths::MCP_FILE),
            self.ws.cwd.join(lumen_core::paths::MCP_FILE),
        ];
        let present: Vec<PathBuf> = paths.into_iter().filter(|path| path.is_file()).collect();
        let config = lumen_provider::load_mcp_config_from_paths(&present);
        ui.workspace = config.servers.iter().map(|s| s.name.clone()).collect();
        ui.warnings = config.warnings;
        self.mcp_read_notes(&mut ui, config.servers);
        ui.trust = Some(if present.is_empty() {
            WorkspaceMcpTrust::NoFile
        } else {
            match lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
                Some(pending) => WorkspaceMcpTrust::Pending {
                    changed: pending.changed,
                },
                None => WorkspaceMcpTrust::Trusted,
            }
        });
        self.app.settings_ui.mcp = ui;
        self.mcp_auth_refresh();
    }

    /// Token cost, last call and launch warnings of every configured server, and the tools that
    /// wait for approval.
    pub(super) fn mcp_read_notes(
        &self,
        ui: &mut McpUi,
        workspace: Vec<lumen_provider::McpServerConfig>,
    ) {
        let mut servers = workspace;
        if let Ok(file) = self.mcp_read_user() {
            let mut sections = file.section(ENABLED_KEY);
            sections.extend(file.section(DISABLED_KEY));
            let mut wrapper = Map::new();
            wrapper.insert(ENABLED_KEY.to_owned(), Value::Object(sections));
            // The user's own server wins a shared name, so it is read last.
            servers.extend(
                lumen_provider::parse_mcp_config(&Value::Object(wrapper).to_string()).servers,
            );
        }
        ui.notes = servers
            .iter()
            .map(|config| {
                let note = McpNote {
                    stats: lumen_provider::mcp_server_stats(
                        &self.host.data_dir,
                        &self.ws.cwd,
                        config,
                    ),
                    unpinned: lumen_provider::unpinned_mcp_package(&config.command, &config.args),
                };
                (config.name.clone(), note)
            })
            .collect();
        match lumen_provider::mcp_tool_changes(&self.host.data_dir) {
            Ok(changes) => ui.changes = changes,
            Err(err) => {
                ui.changes.clear();
                ui.warnings
                    .insert(0, lumen_i18n::error_text::localize(&err.to_string()));
            }
        }
        ui.read_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
    }
}
