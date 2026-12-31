//! Plugin and runtime-extension commands.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use lumen_core::jobs::{Job, JobPoll};

use crate::State;
use crate::status::StatusMessage;

/// A write to `plugin-state.json` (or nothing, for a reload), run on a worker with the data dir.
type PluginChange = Box<dyn FnOnce(&Path) -> Result<(), String> + Send>;

/// Serializes writes to `plugin-state.json` (read, change one field, write back) across workers.
static PLUGIN_STATE_WRITE: Mutex<()> = Mutex::new(());

/// Order in which workers took [`PLUGIN_STATE_WRITE`], so a later continuation never overwrites a
/// newer snapshot with an older one when workers finish out of lock order.
static PLUGIN_STATE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Plugins, automations and projects as one worker read them.
pub(crate) struct LoadedExtensions {
    plugins: Vec<lumen_workspace::plugins::Plugin>,
    automations: lumen_workspace::automations::AutomationStore,
    projects: lumen_workspace::projects::ProjectStore,
}

/// A read of the workspace's extensions running off the UI thread (see
/// [`State::refresh_runtime_extensions_async`]).
pub(crate) struct ExtensionsLoad {
    job: Job<LoadedExtensions>,
    /// The workspace the read was started for; a result for another workspace is dropped.
    cwd: PathBuf,
    /// `State::extensions_epoch` at the start; a plugin change since then makes the result stale.
    epoch: u64,
}

fn load_extensions(cwd: &Path, data_dir: &Path) -> LoadedExtensions {
    LoadedExtensions {
        plugins: lumen_workspace::plugins::discover(cwd, data_dir),
        automations: lumen_workspace::automations::load(data_dir),
        projects: lumen_workspace::projects::load(data_dir),
    }
}

pub(super) fn plugin_mcp_servers(
    plugins: &[lumen_workspace::plugins::Plugin],
) -> Vec<lumen_provider::McpServerConfig> {
    lumen_workspace::plugins::mcp_servers(plugins)
        .into_iter()
        .map(|server| lumen_provider::McpServerConfig {
            name: server.name,
            command: server.command,
            args: server.args,
            env: server.env.into_iter().collect(),
            url: server.url,
            headers: Default::default(),
        })
        .collect()
}

impl State {
    /// Read plugins, automations and projects here. Startup only: it runs before the first frame.
    pub(super) fn refresh_runtime_extensions(&mut self) {
        self.load_runtime_extensions();
        if !self.host.headless {
            self.start_terminal_restore();
        }
    }

    /// Read plugins, automations and projects on the calling thread, without the terminal restore
    /// job the desktop startup also starts (headless workspace setup).
    pub(super) fn load_runtime_extensions(&mut self) {
        let loaded = load_extensions(&self.ws.cwd, &self.host.data_dir);
        self.extensions_loaded(loaded);
    }

    fn extensions_loaded(&mut self, loaded: LoadedExtensions) {
        self.ext.plugins = loaded.plugins;
        self.automation.automations = loaded.automations;
        self.ws.projects = loaded.projects;
    }

    /// Read the extensions on a worker (workspace switch). Plugins belong to the workspace, so
    /// the old workspace's list is dropped at once instead of staying live (its hooks and MCP
    /// servers must not run in the new folder) until the read lands in [`Self::poll_extensions_load`].
    pub(super) fn refresh_runtime_extensions_async(&mut self) {
        if self.host.headless {
            self.load_runtime_extensions();
            return;
        }
        self.ext.plugins.clear();
        let cwd = self.ws.cwd.clone();
        let data_dir = self.host.data_dir.clone();
        let (work_cwd, epoch) = (cwd.clone(), self.host.external.extensions_epoch);
        self.host.external.extensions = Some(ExtensionsLoad {
            job: Job::spawn(move || load_extensions(&work_cwd, &data_dir)),
            cwd,
            epoch,
        });
        self.start_terminal_restore();
    }

    /// Land a finished extensions read. A result for another workspace, or one a plugin change
    /// overtook, is dropped and the read starts again. True when the lists changed.
    pub(crate) fn poll_extensions_load(&mut self) -> bool {
        let Some(load) = self.host.external.extensions.as_ref() else {
            return false;
        };
        let polled = load.job.poll();
        if matches!(polled, JobPoll::Pending) {
            return false;
        }
        let Some(load) = self.host.external.extensions.take() else {
            return false;
        };
        match polled {
            JobPoll::Pending => false,
            JobPoll::Lost => {
                self.status = StatusMessage::error(lumen_i18n::tr(
                    "state.msg.could_not_read_the_workspace_plugins",
                ));
                true
            }
            JobPoll::Done(loaded) => {
                if load.cwd != self.ws.cwd || load.epoch != self.host.external.extensions_epoch {
                    self.refresh_runtime_extensions_async();
                    return false;
                }
                self.extensions_loaded(loaded);
                true
            }
        }
    }

    fn plugin_summary(&self) -> String {
        lumen_workspace::plugins::summary(&self.ext.plugins)
    }

    /// Read the plugins here and now. Unit tests only: the app goes through
    /// [`Self::change_plugins`], which keeps the disk off the UI thread.
    #[cfg(test)]
    pub(super) fn refresh_plugins(&mut self) {
        self.host.external.extensions_epoch = self.host.external.extensions_epoch.wrapping_add(1);
        self.ext.plugins = lumen_workspace::plugins::discover(&self.ws.cwd, &self.host.data_dir);
        if self.ext.plugins.iter().any(|plugin| plugin.changed) {
            self.status = StatusMessage::from(lumen_workspace::plugins::PLUGIN_CHANGED_STATUS);
        }
    }

    pub(super) fn plugin_manifest_hash(&self, id: &str) -> String {
        self.ext
            .plugins
            .iter()
            .find(|plugin| plugin.id == id)
            .map(|plugin| plugin.manifest_hash.clone())
            .unwrap_or_default()
    }

    /// Run `change` (a write to `plugin-state.json`, or nothing for a plain reload) and then
    /// discover the plugins again, both on a worker. `done` words the status line from the plugins
    /// found; a failed change shows its error and leaves the list as it was.
    ///
    /// Writes take [`PLUGIN_STATE_WRITE`]: two quick toggles each read the file, change one field
    /// and write it back, and must not interleave.
    pub(super) fn change_plugins(
        &mut self,
        label: String,
        change: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
        done: impl FnOnce(&[lumen_workspace::plugins::Plugin]) -> String + 'static,
    ) {
        let (cwd, data_dir) = (self.ws.cwd.clone(), self.host.data_dir.clone());
        self.spawn_task(
            label,
            move || {
                let _guard = PLUGIN_STATE_WRITE
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let seq = PLUGIN_STATE_SEQ.fetch_add(1, Ordering::Relaxed);
                change(&data_dir)?;
                Ok((seq, lumen_workspace::plugins::discover(&cwd, &data_dir)))
            },
            move |s, result: Result<(u64, Vec<lumen_workspace::plugins::Plugin>), String>| {
                if let Ok((seq, _)) = &result
                    && *seq <= s.host.external.plugin_snapshot_seq
                {
                    return;
                }
                if result.is_ok() {
                    s.ext.plugin_host.told.clear();
                }
                // A read of the extensions that started earlier may hold the old state.
                s.host.external.extensions_epoch = s.host.external.extensions_epoch.wrapping_add(1);
                match result {
                    Ok((seq, plugins)) if s.task_workspace_is_current() => {
                        s.host.external.plugin_snapshot_seq = seq;
                        let text = done(&plugins);
                        let changed = plugins.iter().any(|plugin| plugin.changed);
                        s.ext.plugins = plugins;
                        s.status = StatusMessage::info(text);
                        if changed {
                            s.status = StatusMessage::from(
                                lumen_workspace::plugins::PLUGIN_CHANGED_STATUS,
                            );
                        }
                    }
                    // The write landed, but this list belongs to the folder left behind; the
                    // workspace switch already started the read for the new one.
                    Ok((seq, _)) => {
                        s.host.external.plugin_snapshot_seq = seq;
                        s.status =
                            StatusMessage::info(lumen_i18n::tr("state.msg.plugin_state_updated"));
                    }
                    Err(err) => {
                        s.status = StatusMessage::error(lumen_i18n::tr_args(
                            "state.msg.plugin_error_err",
                            &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                        ))
                    }
                }
            },
        );
    }

    pub fn toggle_plugin_trusted(&mut self, id: &str) {
        let Some(plugin) = self.ext.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        // A format-2 plugin is allowed through the consent dialog, never by a bare toggle.
        if plugin.v2.is_some() {
            if plugin.trusted {
                self.revoke_plugin_consent(id);
            } else {
                self.request_plugin_consent(id);
            }
            return;
        }
        let next = !plugin.trusted;
        let hash = self.plugin_manifest_hash(id);
        let (plugin, shown) = (plugin.clone(), id.to_owned());
        let verb = if next { "trusted" } else { "untrusted" };
        self.change_plugins(
            format!(
                "Plugin {id}: {}",
                if next { "trusting" } else { "untrusting" }
            ),
            move |data_dir| {
                lumen_workspace::plugins::set_trusted(data_dir, &plugin.key(), next, &hash)
            },
            move |_| format!("Plugin {shown} {verb}"),
        );
    }

    pub fn toggle_plugin_enabled(&mut self, id: &str) {
        let Some(plugin) = self.ext.plugins.iter().find(|plugin| plugin.id == id) else {
            return;
        };
        let next = !plugin.enabled;
        let (plugin, shown) = (plugin.clone(), id.to_owned());
        let verb = if next { "enabled" } else { "disabled" };
        self.change_plugins(
            format!(
                "Plugin {id}: {}",
                if next { "enabling" } else { "disabling" }
            ),
            move |data_dir| lumen_workspace::plugins::set_enabled(data_dir, &plugin.key(), next),
            move |_| format!("Plugin {shown} {verb}"),
        );
    }

    /// The newest audit entries of plugin `id`, one per line.
    fn plugin_audit_text(&mut self, id: &str) -> String {
        let rows = self.plugin_audit_tail(id, 20);
        if rows.is_empty() {
            lumen_i18n::tr("korean.msg.no_audit_entries")
        } else {
            rows.iter()
                .map(|row| {
                    format!(
                        "{} {} {} {} {}",
                        row.plugin,
                        row.outcome,
                        row.method,
                        row.capability.as_deref().unwrap_or("-"),
                        row.detail
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    pub(super) fn handle_plugins_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        if trimmed.is_empty() || trimmed == "list" {
            let summary = self.plugin_summary();
            self.push_system(&summary);
            return;
        }
        let (sub, id) = trimmed
            .split_once(char::is_whitespace)
            .map(|(a, b)| (a, b.trim()))
            .unwrap_or((trimmed, ""));
        let (sub, id) = (sub.to_owned(), id.to_owned());
        match sub.as_str() {
            "install" => return self.install_plugin_source(&id),
            "update" => return self.update_plugin(&id),
            "uninstall" | "remove" => return self.uninstall_plugin(&id),
            "check" => return self.check_plugin_update(&id),
            "catalog" => return self.plugin_catalog_command(&id),
            "allow" | "consent" => return self.request_plugin_consent(&id),
            "audit" => {
                let text = self.plugin_audit_text(&id);
                self.push_system(&text);
                return;
            }
            "open" => {
                let target = self
                    .plugin_surfaces()
                    .into_iter()
                    .find(|(surface, _)| format!("{}:{}", surface.plugin, surface.id) == id);
                match target {
                    Some((surface, _)) => {
                        self.open_plugin_surface(&surface.plugin, surface.page, &surface.id)
                    }
                    None => {
                        self.status = StatusMessage::error(lumen_i18n::tr_args(
                            "plugins.msg.no_surface",
                            &[("id", lumen_i18n::Arg::Str(&id))],
                        ))
                    }
                }
                return;
            }
            _ => {}
        }
        let known = self.ext.plugins.iter().any(|plugin| plugin.id == id);
        if sub == "trust" && !known {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.plugin_error_no_plugin_id_run_plugins_list",
                &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
            ));
            return;
        }
        if sub == "trust"
            && self
                .ext
                .plugins
                .iter()
                .any(|plugin| plugin.id == id && plugin.v2.is_some())
        {
            return self.request_plugin_consent(&id);
        }
        let hash = self.plugin_manifest_hash(&id);
        let work_sub = sub.clone();
        let (cwd, found, name) = (self.ws.cwd.clone(), self.ext.plugins.clone(), id.clone());
        let named = move |dir: &Path| lumen_workspace::plugins::named(dir, &cwd, &found, &name);
        let change: PluginChange = match sub.as_str() {
            "trust" => Box::new(move |dir| {
                lumen_workspace::plugins::set_trusted(dir, &named(dir)?, true, &hash)
            }),
            "untrust" if id == "all" => {
                Box::new(|dir| lumen_workspace::plugins::v2::consent::revoke_all(dir))
            }
            "untrust" => Box::new(move |dir| {
                let key = named(dir)?;
                lumen_workspace::plugins::set_trusted(dir, &key, false, "")?;
                lumen_workspace::plugins::v2::consent::revoke(dir, &key)
            }),
            "enable" | "on" => {
                Box::new(move |dir| lumen_workspace::plugins::set_enabled(dir, &named(dir)?, true))
            }
            "disable" | "off" => {
                Box::new(move |dir| lumen_workspace::plugins::set_enabled(dir, &named(dir)?, false))
            }
            "reload" => Box::new(|_| Ok(())),
            other => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.plugin_error_unknown_plugin_subcommand_other_use_list_tr_914dd1d",
                    &[(
                        "other",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&other)),
                    )],
                ));
                return;
            }
        };
        let label = if sub == "reload" {
            lumen_i18n::tr("korean.msg.reloading_plugins")
        } else {
            format!("Plugin {id}: {sub}")
        };
        self.change_plugins(label, change, move |plugins| {
            if work_sub == "reload" {
                format!(
                    "{} discovered",
                    lumen_provider::count_noun(plugins.len(), "plugin", "plugins")
                )
            } else {
                lumen_i18n::tr_with(
                    "korean.msg.plugin_state_updated",
                    &[("work_sub", &work_sub), ("id", &id)],
                )
            }
        });
    }
}
