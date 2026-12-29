//! State actions on the configured servers.

use super::*;

impl State {
    /// Approve the new definition of a changed tool: the one shown, identified by `hash`.
    pub fn mcp_approve_tool(&mut self, server_id: &str, tool: &str, hash: &str) {
        let result = lumen_provider::approve_mcp_tool(&self.host.data_dir, server_id, tool, hash);
        self.mcp_reload();
        match result {
            Ok(()) => self.settings_note(lumen_i18n::tr_args(
                "settings_a.mcp.approved_note",
                &[(
                    "tool",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&tool)),
                )],
            )),
            Err(err) => self.mcp_fail(lumen_i18n::error_text::localize(&err.to_string())),
        }
    }

    /// The enabled HTTP servers of the user's file: name, address and whether a key header is set.
    pub(in super::super) fn mcp_http_servers(&self) -> Vec<(String, String, bool)> {
        let Ok(file) = self.mcp_read_user() else {
            return Vec::new();
        };
        file.section(ENABLED_KEY)
            .into_iter()
            .filter_map(|(name, value)| {
                let url = value.get("url")?.as_str()?.to_owned();
                let has_key =
                    value
                        .get("headers")
                        .and_then(Value::as_object)
                        .is_some_and(|headers| {
                            headers
                                .keys()
                                .any(|key| key.eq_ignore_ascii_case("authorization"))
                        });
                Some((name, url, has_key))
            })
            .collect()
    }

    pub(super) fn mcp_fail(&mut self, message: impl Into<String>) {
        self.status = StatusMessage::error(message.into());
    }

    /// Enable or disable `name` by moving it between the two sections.
    pub fn mcp_set_enabled(&mut self, name: &str, enable: bool) {
        let result = (|| -> Result<(), String> {
            let mut file = self.mcp_read_user()?;
            let mut enabled = file.section(ENABLED_KEY);
            let mut disabled = file.section(DISABLED_KEY);
            let (from, to) = if enable {
                (&mut disabled, &mut enabled)
            } else {
                (&mut enabled, &mut disabled)
            };
            let Some(value) = from.remove(name) else {
                return Ok(());
            };
            if enable && to.len() >= MAX_SERVERS {
                return Err(lumen_i18n::tr_with(
                    "korean.msg.at_most_servers_are_loaded",
                    &[("MAX_SERVERS", &MAX_SERVERS)],
                ));
            }
            to.insert(name.to_owned(), value);
            file.set_section(ENABLED_KEY, enabled);
            file.set_section(DISABLED_KEY, disabled);
            self.mcp_write_user(&file)
        })();
        match result {
            Ok(()) => {
                self.mcp_reload();
                self.settings_note(if enable {
                    lumen_i18n::tr_args(
                        "state.msg.mcp_server_name_enabled",
                        &[(
                            "name",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                        )],
                    )
                } else {
                    lumen_i18n::tr_args(
                        "state.msg.mcp_server_name_disabled",
                        &[(
                            "name",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                        )],
                    )
                });
            }
            Err(err) => self.mcp_fail(err),
        }
    }

    /// Remove `name` (asks for a second press).
    pub fn mcp_remove(&mut self, name: &str) {
        if !self.settings_confirm(Confirm::McpRemove(name.to_owned())) {
            return;
        }
        self.mcp_remove_confirmed(name);
    }

    /// Remove `name` after the user confirmed it.
    pub(crate) fn mcp_remove_confirmed(&mut self, name: &str) {
        // The server's token leaves with it.
        self.mcp_sign_out(name);
        let result = (|| -> Result<(), String> {
            let mut file = self.mcp_read_user()?;
            let mut enabled = file.section(ENABLED_KEY);
            let mut disabled = file.section(DISABLED_KEY);
            enabled.remove(name);
            disabled.remove(name);
            file.set_section(ENABLED_KEY, enabled);
            file.set_section(DISABLED_KEY, disabled);
            self.mcp_write_user(&file)
        })();
        match result {
            Ok(()) => {
                self.mcp_reload();
                self.settings_note(lumen_i18n::tr_args(
                    "state.msg.mcp_server_name_removed",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                    )],
                ));
            }
            Err(err) => self.mcp_fail(err),
        }
    }

    /// Copy (or move) the workspace's `mcpServers` into the user's own `mcp.json`.
    pub(super) fn mcp_stash_workspace_servers(&mut self, remove_from_workspace: bool) {
        let result = (|| -> Result<usize, String> {
            let paths = [
                self.ws
                    .cwd
                    .join(lumen_core::paths::LUMEN_DIR)
                    .join(lumen_core::paths::MCP_FILE),
                self.ws.cwd.join(lumen_core::paths::MCP_FILE),
            ];
            let Some(path) = paths.into_iter().find(|path| path.is_file()) else {
                return Ok(0);
            };
            let text = std::fs::read_to_string(&path).map_err(|err| {
                lumen_i18n::tr_with(
                    "korean.msg.could_not_read",
                    &[("path", &path.display()), ("err", &err)],
                )
            })?;
            let mut root: Value = serde_json::from_str(&text).map_err(|err| {
                lumen_i18n::tr_with(
                    "korean.msg.is_not_valid_json",
                    &[("path", &path.display()), ("err", &err)],
                )
            })?;
            let Value::Object(ref mut root_map) = root else {
                return Err(lumen_i18n::tr_with(
                    "korean.msg.must_be_a_json_object",
                    &[("path", &path.display())],
                ));
            };
            let servers = root_map
                .get(ENABLED_KEY)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if servers.is_empty() {
                return Ok(0);
            }
            let mut file = self.mcp_read_user()?;
            let mut enabled = file.section(ENABLED_KEY);
            let disabled = file.section(DISABLED_KEY);
            let mut added = Vec::new();
            for (name, value) in &servers {
                if enabled.contains_key(name) || disabled.contains_key(name) {
                    continue;
                }
                if enabled.len() >= MAX_SERVERS {
                    return Err(lumen_i18n::tr_with(
                        "korean.msg.at_most_servers_are_loaded",
                        &[("MAX_SERVERS", &MAX_SERVERS)],
                    ));
                }
                enabled.insert(name.clone(), value.clone());
                added.push(name.clone());
            }
            file.set_section(ENABLED_KEY, enabled);
            file.set_section(DISABLED_KEY, disabled);
            self.mcp_write_user(&file)?;
            if remove_from_workspace && !added.is_empty() {
                if let Some(map) = root_map.get_mut(ENABLED_KEY).and_then(Value::as_object_mut) {
                    for name in &added {
                        map.remove(name);
                    }
                }
                let out = serde_json::to_string_pretty(&Value::Object(root_map.clone()))
                    .map_err(|err| err.to_string())?;
                lumen_core::fsutil::write_private(&path, out).map_err(|err| {
                    lumen_i18n::tr_with(
                        "korean.msg.could_not_write",
                        &[("path", &path.display()), ("err", &err)],
                    )
                })?;
            }
            Ok(added.len())
        })();
        match result {
            Ok(0) => self.settings_note(lumen_i18n::tr("settings_a.mcp.copy_none")),
            Ok(n) => {
                self.mcp_reload();
                self.settings_note(lumen_i18n::tr_args(
                    if remove_from_workspace {
                        "settings_a.mcp.moved_note"
                    } else {
                        "settings_a.mcp.copied_note"
                    },
                    &[("n", lumen_i18n::Arg::Usize(n))],
                ));
            }
            Err(err) => self.mcp_fail(err),
        }
    }

    pub fn mcp_copy_workspace_servers(&mut self) {
        self.mcp_stash_workspace_servers(false);
    }

    pub fn mcp_move_workspace_servers(&mut self) {
        self.mcp_stash_workspace_servers(true);
    }

    /// Approve the workspace's MCP files as they are now.
    pub fn mcp_trust_workspace(&mut self) {
        match lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
            None => self.settings_note(lumen_i18n::tr(
                "state.msg.there_is_no_workspace_mcp_configuration_to_trust",
            )),
            Some(pending) => {
                match lumen_provider::trust_workspace_mcp_in(&self.host.data_dir, &pending) {
                    Ok(()) => {
                        self.ext.forget_mcp_announcement();
                        self.mcp_reload();
                        self.settings_note(lumen_i18n::tr("state.msg.workspace_mcp_servers_trusted_they_start_when_a_tool_needs_them"));
                    }
                    Err(err) => self.mcp_fail(lumen_i18n::tr_args(
                        "state.msg.could_not_trust_the_mcp_servers_err",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                    )),
                }
            }
        }
    }

    pub fn mcp_untrust_workspace(&mut self) {
        match lumen_provider::untrust_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd) {
            Ok(()) => {
                self.ext.forget_mcp_announcement();
                self.mcp_reload();
                self.settings_note(lumen_i18n::tr(
                    "state.msg.workspace_mcp_servers_are_no_longer_trusted",
                ));
            }
            Err(err) => self.mcp_fail(lumen_i18n::tr_args(
                "state.msg.could_not_withdraw_trust_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            )),
        }
    }
}
