//! Syncing the host, running commands and hooks.

use super::*;

impl State {
    // ---- lifecycle ----

    /// Called every tick: keep the runtime in step with the plugin list, publish snapshots, perform
    /// queued plugin actions and collect finished command calls. True when something changed.
    pub(crate) fn plugin_host_tick(&mut self) -> bool {
        if self.host.headless && self.ext.plugins.iter().all(|plugin| plugin.v2.is_none()) {
            return false;
        }
        let mut changed = false;
        let now = Instant::now();
        if self
            .ext
            .plugin_host
            .last_sync
            .is_none_or(|at| now.duration_since(at) >= SYNC_EVERY)
        {
            self.ext.plugin_host.last_sync = Some(now);
            self.plugin_host_sync();
        }
        if self
            .ext
            .plugin_host
            .last_publish
            .is_none_or(|at| now.duration_since(at) >= PUBLISH_EVERY)
        {
            self.ext.plugin_host.last_publish = Some(now);
            self.plugin_publish_snapshots();
        }
        for effect in self.ext.plugin_host.bridge.drain_effects() {
            self.perform_plugin_effect(effect);
            changed = true;
        }
        changed |= self.poll_plugin_calls();
        changed |= self.poll_plugin_catalog();
        self.plugin_catalog_settle();
        let notes: Vec<String> = std::mem::take(
            &mut *self
                .ext
                .plugin_host
                .notes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if let Some(last) = notes.last() {
            self.status = StatusMessage::info(last.clone());
            changed = true;
        }
        changed
    }

    pub(super) fn plugin_host_sync(&mut self) {
        let key = format!(
            "{}|{}",
            self.ws.cwd.display(),
            self.ext
                .plugins
                .iter()
                .filter(|plugin| plugin.v2.is_some())
                .map(|plugin| format!(
                    "{}:{}:{}:{}",
                    plugin.id, plugin.manifest_hash, plugin.trusted, plugin.enabled
                ))
                .collect::<Vec<_>>()
                .join(",")
        );
        if key == self.ext.plugin_host.sync_key {
            return;
        }
        self.ext.plugin_host.sync_key = key;
        self.plugin_sync_contributions();
        let runtime = Arc::clone(&self.ext.plugin_host.runtime);
        let (plugins, cwd) = (self.ext.plugins.clone(), self.ws.cwd.clone());
        let data_dir = self.host.data_dir.clone();
        // Starting a plugin waits for its handshake and theme files are written: never on the UI thread.
        std::thread::spawn(lumen_i18n::inherit(move || {
            sync_theme_files(&data_dir, &plugins);
            crate::plugin_language::reload(&plugins);
            runtime.sync(&plugins, Some(&cwd));
        }));
    }

    /// Push what active plugins contribute into the catalogs that read it: agent rows, skills.
    pub(super) fn plugin_sync_contributions(&mut self) {
        let agents: Vec<lumen_agents::plugin::PluginAgent> =
            registry::entries(&self.ext.plugins, |c| c.agents.as_slice())
                .into_iter()
                .filter_map(|entry| {
                    Some(lumen_agents::plugin::PluginAgent {
                        owner: entry.plugin.id().to_owned(),
                        id: entry.item.id.clone(),
                        name: entry.item.name.clone(),
                        program: plugin_program(entry.plugin, &entry.item.command)?,
                        args: entry.item.args.clone(),
                        env: entry.item.env.clone(),
                    })
                })
                .collect();
        self.sync_plugin_agent_rows(&agents);
        let skills: Vec<crate::chat_context::PluginSkill> =
            registry::entries(&self.ext.plugins, |c| c.skills.as_slice())
                .into_iter()
                .filter_map(|entry| {
                    Some(crate::chat_context::PluginSkill {
                        plugin: entry.plugin.id().to_owned(),
                        name: entry.item.title.clone(),
                        description: entry.item.description.clone(),
                        path: plugin_file(entry.plugin, &entry.item.path)?,
                    })
                })
                .collect();
        if crate::chat_context::set_plugin_skills(&self.host.data_dir.display().to_string(), skills)
        {
            self.skills_invalidate();
        }
    }

    pub(super) fn plugin_publish_snapshots(&mut self) {
        let bridge = &self.ext.plugin_host.bridge;
        let name = self
            .ws
            .cwd
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        bridge.publish(
            "workspace.readContext",
            json!({"displayName": name, "path": self.ws.cwd.display().to_string(), "branch": self.workspace_branch()}),
        );
        bridge.publish(
            "workspace.list",
            json!([{"name": name, "path": self.ws.cwd.display().to_string()}]),
        );
        bridge.publish("appearance.read", json!({"dark": self.app.theme_dark}));
        bridge.publish("terminal.list", json!([]));
        bridge.publish("agents.list", json!([]));
        bridge.publish("automation.list", self.plugin_automation_snapshot());
        bridge.publish("agent.listSessions", json!([]));
    }

    // ---- commands ----

    /// Run a contributed command: a declared action, or a call into the plugin's process.
    pub fn run_plugin_command(&mut self, plugin_id: &str, command_id: &str, args: Value) {
        let Some(v2) = v2_of(&self.ext.plugins, plugin_id).cloned() else {
            self.status = StatusMessage::error(tr_args(
                "plugins.msg.unavailable",
                &[("id", Arg::Str(plugin_id))],
            ));
            return;
        };
        let Some(command) = v2
            .manifest
            .contributes
            .commands
            .iter()
            .find(|command| command.id == command_id)
        else {
            self.status = StatusMessage::error(tr_args(
                "plugins.msg.no_command",
                &[
                    ("id", Arg::Str(plugin_id)),
                    ("command", Arg::Str(command_id)),
                ],
            ));
            return;
        };
        if !self.plugin_active(plugin_id) {
            self.status = StatusMessage::error(tr_args(
                "plugins.msg.needs_consent",
                &[("id", Arg::Str(plugin_id))],
            ));
            return;
        }
        match &command.action {
            Some(Action::Slash(line)) => self.run_plugin_slash(&line.clone()),
            Some(Action::OpenPanel(id)) => self.open_plugin_surface(plugin_id, false, id),
            Some(Action::OpenPage(id)) => self.open_plugin_surface(plugin_id, true, id),
            None => {
                let runtime = Arc::clone(&self.ext.plugin_host.runtime);
                let (plugin, command) = (plugin_id.to_owned(), command_id.to_owned());
                let (work_plugin, work_command) = (plugin.clone(), command.clone());
                self.ext.plugin_host.calls.push(Call {
                    plugin,
                    command,
                    job: Job::spawn(lumen_i18n::inherit(move || {
                        runtime.run_command(&work_plugin, &work_command, &args)
                    })),
                });
                self.status = StatusMessage::info(tr_args(
                    "plugins.msg.running",
                    &[
                        ("plugin", Arg::Str(&v2.manifest.name)),
                        ("command", Arg::Str(command_id)),
                    ],
                ));
            }
        }
    }

    /// Whether a plugin command call is still running off the UI thread.
    pub(crate) fn plugin_calls_pending(&self) -> bool {
        !self.ext.plugin_host.calls.is_empty() || self.plugin_catalog_pending()
    }

    pub(crate) fn poll_plugin_calls(&mut self) -> bool {
        let mut changed = false;
        let mut index = 0;
        while index < self.ext.plugin_host.calls.len() {
            match self.ext.plugin_host.calls[index].job.poll() {
                JobPoll::Pending => index += 1,
                polled => {
                    let call = self.ext.plugin_host.calls.remove(index);
                    let label = format!("{} {}", call.plugin, call.command);
                    self.status = match polled {
                        JobPoll::Done(Ok(_)) => StatusMessage::info(tr_args(
                            "plugins.msg.done",
                            &[("label", Arg::Str(&label))],
                        )),
                        JobPoll::Done(Err(err)) => StatusMessage::error(format!("{label}: {err}")), // plugin-authored text
                        _ => StatusMessage::error(tr_args(
                            "plugins.msg.call_lost",
                            &[("label", Arg::Str(&label))],
                        )),
                    };
                    changed = true;
                }
            }
        }
        changed
    }

    pub(super) fn plugin_active(&self, id: &str) -> bool {
        self.ext
            .plugins
            .iter()
            .any(|plugin| plugin.id == id && plugin.enabled && plugin.trusted)
    }

    /// Palette entries of active plugins: `<Plugin>: <title>`.
    pub(crate) fn plugin_palette_commands(&self) -> Vec<PaletteCommand> {
        let mut out = Vec::new();
        for entry in registry::entries(&self.ext.plugins, |c| c.commands.as_slice()) {
            if !entry.item.palette || out.len() >= MAX_PALETTE_ENTRIES {
                continue;
            }
            let label = format!("{}: {}", entry.plugin.manifest.name, entry.item.title);
            let id = format!("{PALETTE_PREFIX}{}:{}", entry.plugin.id(), entry.item.id);
            out.push(PaletteCommand {
                id: intern(id),
                label: intern(label),
                shortcut: "",
            });
        }
        for entry in registry::entries(&self.ext.plugins, |c| c.terminal_profiles.as_slice()) {
            if out.len() >= MAX_PALETTE_ENTRIES {
                break;
            }
            out.push(PaletteCommand {
                id: intern(format!(
                    "{PALETTE_PREFIX}{}:{TERMINAL_PREFIX}{}",
                    entry.plugin.id(),
                    entry.item.id
                )),
                label: intern(lumen_i18n::tr_with(
                    "korean.msg.new_terminal",
                    &[
                        ("a1", &entry.plugin.manifest.name),
                        ("a2", &entry.item.title),
                    ],
                )),
                shortcut: "",
            });
        }
        out
    }

    /// Run a palette id produced by [`Self::plugin_palette_commands`].
    pub(crate) fn run_plugin_palette(&mut self, id: &str) {
        let Some(rest) = id.strip_prefix(PALETTE_PREFIX) else {
            return;
        };
        if let Some((plugin, command)) = rest.split_once(':') {
            if let Some(profile) = command.strip_prefix(TERMINAL_PREFIX) {
                self.open_plugin_terminal_profile(plugin, profile);
                return;
            }
            self.run_plugin_command(plugin, command, Value::Null);
        }
    }

    /// Fire a plugin keybinding for `chord`, if an active plugin bound it. Built-in chords win.
    pub(crate) fn plugin_chord(&mut self, chord: lumen_input::Chord) -> bool {
        let mut target = None;
        for entry in registry::entries(&self.ext.plugins, |c| c.keybindings.as_slice()) {
            if chord_matches(&entry.item.key, chord) {
                target = Some((entry.plugin.id().to_owned(), entry.item.command.clone()));
                break;
            }
        }
        let Some((plugin, command)) = target else {
            return false;
        };
        self.run_plugin_command(&plugin, &command, Value::Null);
        true
    }

    /// Hook events (`on_turn_complete`, ...) go to plugins that declared them.
    pub(crate) fn plugin_fire_hook(&self, event: &str, payload: &str) {
        if !self.ext.plugins.iter().any(|plugin| plugin.v2.is_some()) {
            return;
        }
        let runtime = Arc::clone(&self.ext.plugin_host.runtime);
        let (event, payload) = (
            event.to_owned(),
            serde_json::from_str::<Value>(payload).unwrap_or_else(|_| json!({"text": payload})),
        );
        std::thread::spawn(lumen_i18n::inherit(move || {
            runtime.fire_hook(&event, &payload)
        }));
    }
}
