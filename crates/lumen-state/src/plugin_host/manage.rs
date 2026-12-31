//! Installing, consenting to, configuring and updating plugins.

use super::*;

impl State {
    // ---- detail, settings, audit ----

    pub fn plugin_selected(&self) -> Option<&str> {
        self.ext.plugin_host.selected.as_deref()
    }

    pub fn toggle_plugin_selected(&mut self, id: &str) {
        self.ext.plugin_host.selected = if self.ext.plugin_host.selected.as_deref() == Some(id) {
            None
        } else {
            Some(id.to_owned())
        };
    }

    pub fn plugin_runtime_status(&self, id: &str) -> Option<RuntimeStatus> {
        self.ext
            .plugin_host
            .runtime
            .status()
            .into_iter()
            .find(|row| row.id == id)
    }

    pub fn plugin_audit_tail(&self, id: &str, limit: usize) -> Vec<AuditEntry> {
        Audit::new(&self.host.data_dir.join("plugins")).tail(Some(id), limit)
    }

    pub fn plugin_update_note(&self, id: &str) -> Option<&str> {
        self.ext
            .plugin_host
            .update_status
            .get(id)
            .map(String::as_str)
    }

    /// Declared settings of a plugin with their current values.
    pub fn plugin_settings(&self, id: &str) -> Vec<(Setting, Option<Value>)> {
        let Some(v2) = v2_of(&self.ext.plugins, id) else {
            return Vec::new();
        };
        let store = PluginStore::new(&self.host.data_dir, id);
        v2.manifest
            .contributes
            .settings
            .iter()
            .map(|setting| {
                (
                    setting.clone(),
                    store
                        .setting_get(&v2.manifest.contributes.settings, &setting.key)
                        .ok()
                        .flatten(),
                )
            })
            .collect()
    }

    pub fn set_plugin_setting(&mut self, id: &str, key: &str, value: Value) {
        let Some(v2) = v2_of(&self.ext.plugins, id).cloned() else {
            return;
        };
        let store = PluginStore::new(&self.host.data_dir, id);
        match store.setting_set(&v2.manifest.contributes.settings, key, value) {
            Ok(()) => {
                self.status = StatusMessage::info(tr_args(
                    "plugins.msg.saved",
                    &[
                        ("plugin", Arg::Str(&v2.manifest.name)),
                        ("key", Arg::Str(key)),
                    ],
                ))
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// Step a boolean setting or cycle an enum setting (the click on a settings row).
    pub fn cycle_plugin_setting(&mut self, id: &str, key: &str) {
        let Some((setting, current)) = self
            .plugin_settings(id)
            .into_iter()
            .find(|(setting, _)| setting.key == key)
        else {
            return;
        };
        let next = match (&setting.ty, &setting.options) {
            (SettingType::Boolean, _) => {
                Value::Bool(!current.and_then(|v| v.as_bool()).unwrap_or(false))
            }
            (_, options) if !options.is_empty() => {
                let at = options
                    .iter()
                    .position(|(value, _)| Some(value) == current.as_ref())
                    .map_or(0, |i| (i + 1) % options.len());
                options[at].0.clone()
            }
            _ => return,
        };
        self.set_plugin_setting(id, key, next);
    }

    /// Start editing a text or number setting in the shared plugin text field.
    pub fn begin_plugin_setting_edit(&mut self, id: &str, key: &str) {
        let current = self
            .plugin_settings(id)
            .into_iter()
            .find(|(setting, _)| setting.key == key)
            .and_then(|(_, value)| value);
        let text = match current {
            Some(Value::String(text)) => text,
            Some(other) => other.to_string(),
            None => String::new(),
        };
        self.ext.plugin_host.editing = Some(Editing::Setting {
            plugin: id.to_owned(),
            key: key.to_owned(),
        });
        self.settings_set_text(crate::SettingsField::PluginValue, &text);
        self.settings_focus_field(crate::SettingsField::PluginValue);
    }

    /// The `(plugin, setting key)` being edited in the Plugins pane's text field.
    pub fn plugin_editing_setting(&self) -> Option<(&str, &str)> {
        match &self.ext.plugin_host.editing {
            Some(Editing::Setting { plugin, key }) => Some((plugin.as_str(), key.as_str())),
            _ => None,
        }
    }

    /// Enter in the plugin text field: store the value.
    pub(crate) fn plugin_commit_edit(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(crate::SettingsField::PluginValue)
            .to_owned();
        match self.ext.plugin_host.editing.take() {
            Some(Editing::Setting { plugin, key }) => {
                let number = self
                    .plugin_settings(&plugin)
                    .into_iter()
                    .find(|(s, _)| s.key == key)
                    .is_some_and(|(s, _)| matches!(s.ty, SettingType::Number { .. }));
                let value = if number {
                    serde_json::from_str::<Value>(text.trim()).unwrap_or(Value::String(text))
                } else {
                    Value::String(text)
                };
                self.set_plugin_setting(&plugin, &key, value);
            }
            Some(form @ Editing::FormField { .. }) => self.ext.plugin_host.editing = Some(form),
            None => {}
        }
        self.settings_blur();
    }

    /// The detail rows of a format-2 plugin, or `None` for a format-1 plugin.
    pub fn plugin_detail(&self, id: &str) -> Option<PluginDetail> {
        let plugin = self.ext.plugins.iter().find(|plugin| plugin.id == id)?;
        let v2 = plugin.v2.as_ref()?;
        let summary = summarize(v2);
        let capabilities = summary
            .capabilities
            .iter()
            .map(|row| DetailCapability {
                title: cap_title(row.kind),
                description: cap_desc(row.kind),
                scope: row.scope.clone(),
                sensitive: row.sensitive,
                granted: row.granted,
            })
            .chain(gate_detail(v2))
            .collect();
        let settings = self
            .plugin_settings(id)
            .into_iter()
            .map(|(setting, value)| {
                let kind = match (&setting.ty, setting.options.is_empty()) {
                    (SettingType::Boolean, _) => DetailSettingKind::Switch(
                        value.as_ref().and_then(Value::as_bool).unwrap_or(false),
                    ),
                    (_, false) => {
                        let label = setting
                            .options
                            .iter()
                            .find(|(option, _)| Some(option) == value.as_ref())
                            .map_or_else(
                                || tr("plugins.detail.empty_value"),
                                |(_, label)| label.clone(),
                            );
                        DetailSettingKind::Choice(label)
                    }
                    _ => DetailSettingKind::Text(match &value {
                        Some(Value::String(text)) => text.clone(),
                        Some(other) => other.to_string(),
                        None => tr("plugins.detail.empty_value"),
                    }),
                };
                DetailSetting {
                    key: setting.key,
                    title: setting.title,
                    description: setting.description,
                    kind,
                }
            })
            .collect();
        let process = (v2.manifest.profile
            == lumen_workspace::plugins::v2::profile::Profile::Command
            && plugin.trusted)
            .then(|| match self.plugin_runtime_status(id) {
                Some(status)
                    if status.state == lumen_workspace::plugins::v2::runtime::RunState::Running =>
                {
                    tr("plugins.detail.process_running")
                }
                Some(status) if status.last_error.is_some() => tr_args(
                    "plugins.detail.process_failed",
                    &[(
                        "error",
                        Arg::Str(status.last_error.as_deref().unwrap_or_default()),
                    )],
                ),
                _ => tr("plugins.detail.process_idle"),
            });
        Some(PluginDetail {
            id: id.to_owned(),
            profile_line: profile_line(summary.profile),
            source: v2.provenance.as_ref().map(|p| {
                tr_args(
                    "plugins.detail.source_line",
                    &[
                        ("kind", Arg::Str(p.kind.name())),
                        (
                            "origin",
                            Arg::Str(&format!(
                                "{}{}",
                                p.origin,
                                p.commit
                                    .as_deref()
                                    .map(|c| format!(
                                        " @ {}",
                                        c.chars().take(10).collect::<String>()
                                    ))
                                    .unwrap_or_default()
                            )),
                        ),
                    ],
                )
            }),
            capabilities,
            contributions: contribution_labels(&summary),
            warnings: localized_warnings(v2, summary.profile),
            settings,
            activity: self
                .plugin_audit_tail(id, 5)
                .into_iter()
                .rev()
                .map(|row| format!("{} {} {}", row.outcome, row.method, row.detail))
                .collect(),
            process,
            update_note: self.plugin_update_note(id).map(str::to_owned),
            surfaces: if plugin.trusted && plugin.enabled {
                self.plugin_surfaces()
                    .into_iter()
                    .filter(|(surface, _)| surface.plugin == id)
                    .collect()
            } else {
                Vec::new()
            },
            installed: self.plugin_is_installed(id),
            trusted: plugin.trusted,
            stale: summary.stale.is_some(),
        })
    }

    // ---- consent ----

    /// Open the consent dialog for a plugin (format 2) or trust a format-1 plugin directly.
    pub(crate) fn request_plugin_consent(&mut self, id: &str) {
        let Some(plugin) = self.ext.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        let Some(v2) = plugin.v2.clone() else {
            return;
        };
        let summary = summarize(&v2);
        let name = v2.manifest.name.clone();
        // The title names the plugin; the body starts with how it runs.
        let mut body = profile_line(summary.profile);
        let gate = gate_row(&v2.manifest);
        if summary.capabilities.is_empty() && gate.is_none() {
            body.push_str("\n\n");
            body.push_str(&tr("plugins.consent.no_permissions"));
        } else {
            body.push_str("\n\n");
            body.push_str(&tr("plugins.consent.permissions"));
            if let Some((title, desc)) = &gate {
                body.push_str(&format!("\n! {title}: {desc}"));
            }
            for row in &summary.capabilities {
                let scope = if row.scope.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", row.scope)
                };
                body.push_str(&format!(
                    "\n{} {}{scope}: {}",
                    if row.sensitive { "!" } else { "-" },
                    cap_title(row.kind),
                    cap_desc(row.kind)
                ));
            }
        }
        let adds = contribution_labels(&summary);
        if !adds.is_empty() {
            body.push_str("\n\n");
            body.push_str(&tr_args(
                "plugins.consent.adds",
                &[("list", Arg::Str(&adds.join(", ")))],
            ));
        }
        let programs = programs::program_lines(&v2.manifest.contributes);
        if !programs.is_empty() {
            body.push_str("\n\n");
            body.push_str(&tr("plugins.consent.programs"));
            for line in programs {
                body.push('\n');
                body.push_str(&line);
            }
        }
        let warning = localized_warnings(&v2, summary.profile).into_iter().next();
        let stale = summary.stale.is_some();
        self.set_confirm(crate::ConfirmState {
            kind: crate::ConfirmKind::PluginConsent { id: id.to_owned() },
            title: tr_args(
                if stale {
                    "plugins.consent.title_changed"
                } else {
                    "plugins.consent.title"
                },
                &[("name", Arg::Str(&name))],
            ),
            body,
            confirm_label: tr("plugins.consent.allow"),
            destructive: false,
            input: None,
            input_cursor: 0,
            focus: crate::ConfirmFocus::Cancel,
            error: None,
            warning,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// The Allow button of the consent dialog: grant everything the manifest declares.
    pub(crate) fn grant_plugin_consent(&mut self, id: &str) {
        let Some(plugin) = self.ext.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        let plugin = plugin.clone();
        let id = id.to_owned();
        let shown = plugin.manifest.name.clone();
        self.change_plugins(
            lumen_i18n::tr_with("korean.msg.plugin_consent", &[("id", &id)]),
            move |dir| consent::grant_plugin(dir, &plugin),
            move |_| format!("Allowed {shown}"),
        );
    }

    pub(crate) fn revoke_plugin_consent(&mut self, id: &str) {
        let Some(plugin) = self.ext.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        let (plugin, id) = (plugin.clone(), id.to_owned());
        let shown = id.clone();
        self.change_plugins(
            lumen_i18n::tr_with("korean.msg.plugin_withdrawing_consent", &[("id", &id)]),
            move |dir| consent::revoke(dir, &plugin.key()),
            move |_| lumen_i18n::tr_with("korean.msg.withdrew_consent_from", &[("shown", &shown)]),
        );
    }

    // ---- install, update, uninstall ----

    /// Install from the text in the Plugins pane's source field.
    pub fn install_plugin_from_field(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(crate::SettingsField::PluginSource)
            .trim()
            .to_owned();
        self.install_plugin_source(&text);
        self.settings_set_text(crate::SettingsField::PluginSource, "");
    }

    /// Install a plugin from a git URL, a folder or an archive (the `/plugins install` argument).
    pub fn install_plugin_source(&mut self, text: &str) {
        let text = text.trim().to_owned();
        let source = match Source::parse(&text) {
            Ok(source) => source,
            Err(err) => {
                self.status = StatusMessage::error(err);
                return;
            }
        };
        self.note_feature("plugins");
        let data_dir = self.host.data_dir.clone();
        self.change_plugins(
            lumen_i18n::tr_with("korean.msg.installing_plugin_from", &[("text", &text)]),
            move |_| install::install(&data_dir, &source, &SystemGit, &lumen_version()).map(|_| ()),
            move |_| tr("korean.msg.plugin_installed_review_its_permissions"),
        );
    }

    pub fn check_plugin_update(&mut self, id: &str) {
        let (data_dir, work_id, shown) = (self.host.data_dir.clone(), id.to_owned(), id.to_owned());
        self.spawn_task(
            lumen_i18n::tr_with("korean.msg.checking_for_updates", &[("id", &id)]),
            move || install::check_update(&data_dir, &work_id, &SystemGit),
            move |s, result| {
                let note = match result {
                    Ok(UpdateStatus::UpToDate) => tr("korean.msg.up_to_date"),
                    Ok(UpdateStatus::Available { latest, .. }) => lumen_i18n::tr_with(
                        "korean.msg.update_available",
                        &[("a1", &(latest.chars().take(10).collect::<String>()))],
                    ),
                    Ok(UpdateStatus::Unknown(why)) => why,
                    Err(err) => err,
                };
                s.ext.plugin_host.update_status.insert(shown, note);
            },
        );
    }

    pub fn update_plugin(&mut self, id: &str) {
        let (data_dir, work_id, shown) = (self.host.data_dir.clone(), id.to_owned(), id.to_owned());
        self.change_plugins(
            lumen_i18n::tr_with("korean.msg.updating_plugin", &[("id", &id)]),
            move |_| install::update(&data_dir, &work_id, &SystemGit, &lumen_version()).map(|_| ()),
            move |_| {
                lumen_i18n::tr_with(
                    "korean.msg.updated_it_needs_your_consent_again",
                    &[("shown", &shown)],
                )
            },
        );
    }

    pub fn uninstall_plugin(&mut self, id: &str) {
        let (data_dir, work_id, shown) = (self.host.data_dir.clone(), id.to_owned(), id.to_owned());
        self.ext.plugin_host.selected = None;
        self.change_plugins(
            lumen_i18n::tr_with("korean.msg.removing_plugin", &[("id", &id)]),
            move |_| install::uninstall(&data_dir, &work_id, false),
            move |_| format!("Removed {shown}"),
        );
    }

    /// True for a plugin that was installed by Lumen (it has provenance and sits in the data dir).
    pub fn plugin_is_installed(&self, id: &str) -> bool {
        self.ext.plugins.iter().any(|plugin| {
            plugin.id == id
                && plugin.source == "local"
                && plugin.v2.as_ref().is_some_and(|v2| v2.provenance.is_some())
        })
    }
}
