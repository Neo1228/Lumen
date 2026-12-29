//! Plugin contributions that act on the app: terminal profiles, context-menu rows, and the host
//! effects `terminal.create`, `workspace.open` and `automation.*`.
//!
//! Every effect here runs on the UI thread after the host API already checked the capability and
//! scope; this file adds the app-side limits (folders stay inside the workspace, text is bounded).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use lumen_workspace::plugins::v2::audit::{Audit, Outcome};
use lumen_workspace::plugins::v2::bridge::Effect;
use lumen_workspace::plugins::v2::registry;

use crate::State;
use crate::menus::{MenuAction, MenuEntry};
use crate::plugin_host::plugin_program;
use crate::status::StatusMessage;

const MAX_TEXT: usize = 32 * 1024;

/// How the next shell is started instead of the configured one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TerminalOverride {
    /// `None`: the configured shell.
    pub(crate) program: Option<String>,
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) cwd: Option<PathBuf>,
}

/// The context-menu target a menu key belongs to, with the path it points at when it has one.
pub(crate) fn menu_target(key: &str) -> Option<(&'static str, Option<String>)> {
    let local = match key.strip_prefix("dock.") {
        Some(rest) => rest.split_once('.').map_or(rest, |(_, tail)| tail),
        None => key,
    };
    if let Some(path) = key.strip_prefix("file.") {
        return Some(("file", Some(path.to_owned())));
    }
    if let Some(path) = key.strip_prefix("dir.") {
        return Some(("folder", Some(path.to_owned())));
    }
    if let Some(tail) = key
        .strip_prefix("scm.row.")
        .or_else(|| key.strip_prefix("scm.dir."))
    {
        return Some((
            "git-change",
            tail.split_once('.').map(|(_, path)| path.to_owned()),
        ));
    }
    if key.starts_with("editor.tab.") {
        return Some(("editor", None));
    }
    if local.starts_with("terminal.") {
        return Some(("terminal", None));
    }
    if key.starts_with("tab.") || key.starts_with("dock.") {
        return Some(("tab", None));
    }
    None
}

fn bounded(value: Option<&Value>, max: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| text.chars().count() <= max && !text.contains('\0'))
        .map(str::to_owned)
}

impl State {
    fn plugin_unsupported(&self, plugin: &str, method: &str, why: &str) {
        Audit::new(&self.host.data_dir.join("plugins")).record(
            plugin,
            method,
            None,
            Outcome::Error,
            why,
        );
    }

    /// Rows plugins add to the menu opened on `key`.
    pub(crate) fn plugin_context_rows(&self, key: &str) -> Vec<MenuEntry> {
        let Some((target, path)) = menu_target(key) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for entry in registry::entries(&self.ext.plugins, |c| c.context_menus.as_slice()) {
            if entry.item.target != target {
                continue;
            }
            let label = format!("{}: {}", entry.plugin.manifest.name, entry.item.title);
            rows.push(MenuEntry {
                label,
                action: MenuAction::PluginCommand {
                    plugin: entry.plugin.id().to_owned(),
                    command: entry.item.command.clone(),
                    target: target.to_owned(),
                    path: path.clone().unwrap_or_default(),
                },
                separator_before: rows.is_empty(),
                destructive: false,
                enabled: true,
                checked: false,
                submenu: Vec::new(),
            });
        }
        rows
    }

    /// "New terminal" rows for terminal profiles plugins contribute.
    pub(crate) fn plugin_terminal_rows(&self) -> Vec<MenuEntry> {
        registry::entries(&self.ext.plugins, |c| c.terminal_profiles.as_slice())
            .into_iter()
            .enumerate()
            .map(|(index, entry)| MenuEntry {
                label: format!(
                    "Terminal: {} ({})",
                    entry.item.title, entry.plugin.manifest.name
                ),
                action: MenuAction::PluginTerminal {
                    plugin: entry.plugin.id().to_owned(),
                    profile: entry.item.id.clone(),
                },
                separator_before: index == 0,
                destructive: false,
                enabled: true,
                checked: false,
                submenu: Vec::new(),
            })
            .collect()
    }

    /// Run a context-menu command with the clicked target as its argument.
    pub(crate) fn run_plugin_menu_command(
        &mut self,
        plugin: &str,
        command: &str,
        target: &str,
        path: &str,
    ) {
        let absolute = if path.is_empty() {
            String::new()
        } else if Path::new(path).is_absolute() {
            path.to_owned()
        } else {
            self.ws.cwd.join(path).display().to_string()
        };
        self.run_plugin_command(
            plugin,
            command,
            json!({"target": target, "path": path, "absolutePath": absolute}),
        );
    }

    /// Open a terminal with a profile a plugin contributes.
    pub(crate) fn open_plugin_terminal_profile(&mut self, plugin: &str, profile: &str) -> bool {
        let Some(v2) = self
            .ext
            .plugins
            .iter()
            .find(|row| row.id == plugin && row.enabled && row.trusted)
            .and_then(|row| row.v2.clone())
        else {
            return false;
        };
        let Some(found) = v2
            .manifest
            .contributes
            .terminal_profiles
            .iter()
            .find(|row| row.id == profile)
        else {
            return false;
        };
        let Some(program) = plugin_program(&v2, &found.program) else {
            self.status = StatusMessage::error(format!("{}: {}", found.title, found.program));
            return false;
        };
        self.start_plugin_terminal(TerminalOverride {
            program: Some(program),
            args: found.args.clone(),
            env: found.env.clone(),
            cwd: None,
        })
    }

    /// Start a terminal tab whose shell the override describes.
    pub(crate) fn start_plugin_terminal(&mut self, spawn: TerminalOverride) -> bool {
        *self
            .ext
            .plugin_host
            .terminal_override
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(spawn);
        let had_terminal = self.terms.term.session.is_some()
            || self.terms.term.tabs.iter().any(|tab| tab.session.is_some());
        let started = if had_terminal {
            if self.center_tab() != crate::CenterTab::Terminal {
                self.open_terminal();
            }
            self.terminal_new_tab()
        } else {
            self.open_terminal();
            self.terms.term.session.is_some()
        };
        self.ext
            .plugin_host
            .terminal_override
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if started {
            self.set_focus(crate::types::FocusArea::Terminal);
        }
        started
    }

    /// The folder a plugin asked for, when it is the workspace or inside it.
    fn plugin_workspace_dir(&self, text: &str) -> Option<PathBuf> {
        let wanted = if Path::new(text).is_absolute() {
            PathBuf::from(text)
        } else {
            self.ws.cwd.join(text)
        };
        let root = lumen_common::paths::canonicalize(&self.ws.cwd).ok()?;
        let dir = lumen_common::paths::canonicalize(wanted).ok()?;
        (dir.is_dir() && dir.starts_with(root)).then_some(dir)
    }

    /// Effects of the app-facing host methods. `false` when `effect` is not one of them.
    pub(crate) fn perform_plugin_app_effect(&mut self, effect: &Effect) -> bool {
        let plugin = effect.plugin.as_str();
        let params = &effect.params;
        match effect.method.as_str() {
            "terminal.create" => {
                let spawned = if let Some(profile) = bounded(params.get("profile"), 128) {
                    self.open_plugin_terminal_profile(plugin, &profile)
                } else {
                    let cwd = bounded(params.get("cwd"), 4096);
                    match cwd.as_deref().map(|text| self.plugin_workspace_dir(text)) {
                        Some(None) => {
                            self.plugin_unsupported(
                                plugin,
                                "terminal.create",
                                "cwd must be a folder inside the workspace",
                            );
                            return true;
                        }
                        Some(Some(dir)) => self.start_plugin_terminal(TerminalOverride {
                            cwd: Some(dir),
                            ..TerminalOverride::default()
                        }),
                        None => self.start_plugin_terminal(TerminalOverride::default()),
                    }
                };
                if spawned && let Some(text) = bounded(params.get("text"), MAX_TEXT) {
                    self.terminal_text(&text);
                    if params
                        .get("enter")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        self.terminal_send(b"\r");
                    }
                }
                true
            }
            "terminal.focus" => {
                self.open_terminal();
                true
            }
            "terminal.close" => {
                self.terminal_close_active_tab();
                true
            }
            "workspace.open" => {
                let text = bounded(params.get("path"), 4096).unwrap_or_default();
                let path = PathBuf::from(&text);
                if text.is_empty() || !path.is_absolute() || !path.is_dir() {
                    self.plugin_unsupported(
                        plugin,
                        "workspace.open",
                        "path must be an existing absolute folder",
                    );
                } else {
                    let path = lumen_common::paths::canonicalize(&path).unwrap_or(path);
                    self.open_workspace_row(&path.display().to_string());
                }
                true
            }
            "automation.create" | "automation.update" | "automation.delete" => {
                self.perform_plugin_automation(effect);
                true
            }
            _ => false,
        }
    }

    fn perform_plugin_automation(&mut self, effect: &Effect) {
        let plugin = effect.plugin.as_str();
        let method = effect.method.as_str();
        let params = &effect.params;
        let text = |key: &str, max: usize| bounded(params.get(key), max);
        let result: Result<String, String> = (|| {
            use lumen_workspace::automations as store;
            if method == "automation.delete" {
                let id = text("id", 128).ok_or("id is required")?;
                store::remove(&mut self.automation.automations, &id).map_err(|e| e.to_string())?;
                store::save(&self.automation.automations).map_err(|e| e.to_string())?;
                return Ok(format!("deleted {id}"));
            }
            let existing = if method == "automation.update" {
                let id = text("id", 128).ok_or("id is required")?;
                Some(
                    self.automation
                        .automations
                        .items
                        .iter()
                        .find(|item| item.id == id)
                        .cloned()
                        .ok_or("no automation with that id")?,
                )
            } else {
                None
            };
            let pick = |key: &str, max: usize, old: Option<&str>| -> Result<String, String> {
                match params.get(key) {
                    None | Some(Value::Null) => old
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{key} is required")),
                    Some(_) => text(key, max)
                        .ok_or_else(|| format!("{key}: text of at most {max} characters")),
                }
            };
            let name = pick("name", 200, existing.as_ref().map(|a| a.name.as_str()))?;
            let schedule = pick(
                "schedule",
                200,
                existing.as_ref().map(|a| a.schedule.as_str()),
            )?;
            let prompt = pick(
                "prompt",
                MAX_TEXT,
                existing.as_ref().map(|a| a.prompt.as_str()),
            )?;
            let precheck = pick(
                "precheck",
                4096,
                Some(existing.as_ref().map_or("", |a| a.precheck.as_str())),
            )?;
            let default_workspace = existing.as_ref().map_or_else(
                || self.ws.cwd.display().to_string(),
                |a| a.workspace.clone(),
            );
            let wanted = pick("workspace", 4096, Some(&default_workspace))?;
            let workspace = self
                .plugin_workspace_dir(&wanted)
                .ok_or("workspace must be the open folder or inside it")?
                .display()
                .to_string();
            let fresh = params
                .get("freshWorktree")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| existing.as_ref().is_some_and(|a| a.fresh_worktree));
            let item = match &existing {
                Some(old) => store::update(
                    &mut self.automation.automations,
                    &old.id,
                    &name,
                    &schedule,
                    &workspace,
                    &prompt,
                    &precheck,
                    fresh,
                ),
                None => store::add_with_options(
                    &mut self.automation.automations,
                    &name,
                    &schedule,
                    &workspace,
                    &prompt,
                    &precheck,
                    fresh,
                ),
            }
            .map_err(|e| e.to_string())?;
            store::save(&self.automation.automations).map_err(|e| e.to_string())?;
            Ok(item.id)
        })();
        match result {
            Ok(detail) => {
                Audit::new(&self.host.data_dir.join("plugins")).record(
                    plugin,
                    method,
                    None,
                    Outcome::Allowed,
                    &detail,
                );
                self.save();
            }
            Err(err) => self.plugin_unsupported(plugin, method, &err),
        }
    }

    /// The `automation.list` answer: what the user's automations are.
    pub(crate) fn plugin_automation_snapshot(&self) -> Value {
        Value::Array(
            self.automation
                .automations
                .items
                .iter()
                .map(|item| {
                    json!({
                        "id": item.id, "name": item.name, "schedule": item.schedule,
                        "workspace": item.workspace, "prompt": item.prompt,
                        "precheck": item.precheck, "enabled": item.enabled,
                        "freshWorktree": item.fresh_worktree,
                    })
                })
                .collect(),
        )
    }
}
