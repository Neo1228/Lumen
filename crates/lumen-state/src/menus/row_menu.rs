//! The overflow menu of a list row: history, skills, automations, MCP servers, the workspace
//! board and dashboard cards.
//!
//! A row shows its primary action and a "⋯" button; everything else lives here. The same rows
//! answer the ⋯ button, a right-click on the row and the Menu key or Shift+F10, because all
//! three ask [`State::context_menu_entries`] with a key of the row.

use std::path::Path;

use crate::State;
use crate::cli_accounts::CliKind;
use crate::history::HistoryRange;
use crate::overlay_dialogs::{ConfirmFocus, ConfirmKind, ConfirmState};
use crate::pane_prefs::AgentPermission;
use crate::skills::SkillFilter;
use lumen_i18n::{Arg, tr, tr_args, tr_source};
use lumen_workspace::skills::{SkillKind, SkillScope};

use super::{MenuAction, MenuEntry, after_separator, disabled_unless, entry};

/// What a row menu acts on. Ids, not positions: the list can change while the menu is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowTarget {
    /// A chat on the history page, by session id.
    History(String),
    /// A skill or command, by its file path.
    Skill(String),
    /// An automation, by id.
    Automation(String),
    /// A user MCP server, by name.
    Mcp(String),
    /// A workspace on the board, by worktree path.
    Board(String),
    /// A provider profile, by id.
    Account(String),
    /// A managed CLI sign-in.
    CliAccount(CliKind, String),
}

/// One choice of a filter or "New" button's menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// History page: the workspace filter (`None`: every workspace).
    HistoryWorkspace(Option<String>),
    /// History page: the model filter (`None`: every model).
    HistoryModel(Option<String>),
    /// History page: the date filter.
    HistoryRange(HistoryRange),
    /// Skills page: which kinds to show.
    Skills(SkillFilter),
    /// Skills page: create a skill or command from the template.
    NewSkill(SkillKind),
    /// Skills page: the install-from-source dialog.
    InstallSkill,
    /// Automation editor: the agent (empty: Lumen chat).
    AutomationAgent(String),
    /// Automation editor: the schedule's time zone.
    AutomationZone(String),
    /// Agent preset editor: the agent CLI.
    PresetAgent(String),
    /// Agent preset editor: the model (empty: the agent's saved one).
    PresetModel(String),
    /// Agent preset editor: the permission mode (`None`: the agent's saved one).
    PresetPermission(Option<AgentPermission>),
    /// Quick commands dialog: the agent of the next command (empty: the default).
    QuickAgent(String),
}

/// A row menu command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowOp {
    Open,
    Fork,
    Rename,
    Export,
    CopyTitle,
    Share,
    Reveal,
    Toggle,
    Edit,
    RunNow,
    RunPrompt,
    Sleep,
    /// Delete or remove: asks first unless the deletion can be undone.
    Remove,
}

fn row(target: &RowTarget, label: &str, op: RowOp) -> MenuEntry {
    entry(label, MenuAction::Row(target.clone(), op))
}

/// The destructive row: last, set apart, in the destructive ink.
fn danger_row(target: &RowTarget, label: &str, op: RowOp) -> MenuEntry {
    MenuEntry {
        destructive: true,
        ..after_separator(row(target, label, op))
    }
}

/// One choice of a picker: the current one carries the check mark.
fn choice(label: String, pick: Pick, checked: bool) -> MenuEntry {
    MenuEntry {
        checked,
        ..entry(&label, MenuAction::Pick(pick))
    }
}

/// The catalog id of a preset's permission choice.
const fn permission_id(mode: Option<AgentPermission>) -> &'static str {
    match mode {
        None => "chat_agents.ux.preset.permission_saved",
        Some(AgentPermission::Ask) => "chat_agents.ux.preset.permission_ask",
        Some(AgentPermission::Auto) => "chat_agents.ux.preset.permission_auto",
        Some(AgentPermission::Full) => "chat_agents.ux.preset.permission_full",
    }
}

/// Disclosure id of the AI Accounts profile form.
const ACCOUNT_FORM: &str = "account-form";

/// The index after the first matching prefix of `key`.
fn index_after(key: &str, prefixes: &[&str]) -> Option<usize> {
    prefixes
        .iter()
        .find_map(|prefix| key.strip_prefix(prefix))?
        .parse()
        .ok()
}

/// The name after `marker`, wherever a pane prefix puts it.
fn name_after<'a>(key: &'a str, markers: &[&str]) -> Option<&'a str> {
    markers
        .iter()
        .find_map(|marker| key.split_once(marker).map(|(_, name)| name))
}

impl State {
    /// Open the menu of the row element `key` under the pointer, as its ⋯ button does. A key
    /// press on the button has put the pointer on the button first.
    pub fn open_row_menu(&mut self, key: &str) {
        let (x, y) = self.frame.pointer;
        self.open_context_menu_at(x, y + 12.0, key);
    }

    /// The menu of the row element `key`, or `None` when `key` is not a list row.
    pub(super) fn row_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        if let Some(id) = ["history.open.", "history.more.", "history.select."]
            .iter()
            .find_map(|prefix| key.strip_prefix(prefix))
        {
            return Some(self.history_row_menu(id));
        }
        if let Some(index) = index_after(
            key,
            &[
                "skills.item.",
                "skills.more.",
                "skills.toggle.",
                "skills.update.",
                "skills.review.",
            ],
        ) {
            return Some(self.skill_row_menu(index));
        }
        if let Some(id) = [
            "automation.row.",
            "automations.more.",
            "automations.toggle.",
            "automations.run.",
        ]
        .iter()
        .find_map(|prefix| key.strip_prefix(prefix))
        {
            return Some(self.automation_row_menu(id));
        }
        if let Some(name) = name_after(key, &["settings.mcp.more.", "settings.mcp.toggle."]) {
            return Some(self.mcp_row_menu(name));
        }
        if let Some(id) = name_after(key, &["settings.account.more.", "settings.account.use."]) {
            let target = RowTarget::Account(id.to_owned());
            return Some(vec![
                row(&target, &tr("settings.edit"), RowOp::Edit),
                danger_row(&target, &tr("settings.remove"), RowOp::Remove),
            ]);
        }
        for kind in [CliKind::Claude, CliKind::Codex] {
            let prefix = format!("settings.cli.{}.more.", kind.id());
            if let Some(id) = name_after(key, &[prefix.as_str()]) {
                let target = RowTarget::CliAccount(kind, id.to_owned());
                return Some(vec![danger_row(
                    &target,
                    &tr("settings.remove"),
                    RowOp::Remove,
                )]);
            }
        }
        let board = index_after(key, &["board.row.", "board.more."]).or_else(|| {
            // The keyboard sits in the prompt field while arrows move the board's cursor.
            let view = (key == "board.prompt")
                .then(|| self.board_view())
                .flatten()?;
            Some(view.cursor)
        });
        if let Some(index) = board {
            return Some(self.board_row_menu(index));
        }
        if let Some(index) = index_after(
            key,
            &[
                "dashboard.card.body.",
                "dashboard.more.",
                "dashboard.approve.",
                "dashboard.review.",
            ],
        ) {
            return Some(self.dashboard_card_menu(index));
        }
        None
    }

    fn history_row_menu(&self, id: &str) -> Vec<MenuEntry> {
        if self.chats.session_position(id).is_none() {
            return Vec::new();
        }
        let target = RowTarget::History(id.to_owned());
        vec![
            row(&target, &tr("history.open"), RowOp::Open),
            row(&target, &tr("history.fork"), RowOp::Fork),
            row(&target, "Rename", RowOp::Rename),
            row(&target, &tr("history.export"), RowOp::Export),
            row(&target, "Copy Title", RowOp::CopyTitle),
            danger_row(&target, &tr("history.delete"), RowOp::Remove),
        ]
    }

    fn skill_row_menu(&self, index: usize) -> Vec<MenuEntry> {
        let Some(item) = self.skills_visible().into_iter().nth(index) else {
            return Vec::new();
        };
        let target = RowTarget::Skill(item.path.to_string_lossy().into_owned());
        let installable = item.kind != SkillKind::Instructions;
        let mut rows = vec![row(&target, &tr("skills.open"), RowOp::Open)];
        if installable {
            let toggle = tr(if item.enabled {
                "skills.disable"
            } else {
                "skills.enable"
            });
            rows.push(row(&target, &toggle, RowOp::Toggle));
            rows.push(row(&target, &tr("skills.share"), RowOp::Share));
        }
        rows.push(row(&target, super::file_ops::reveal_label(), RowOp::Reveal));
        // A plugin owns its skills; anything else can go to the Trash.
        if installable && item.scope != SkillScope::Plugin {
            rows.push(danger_row(&target, &tr("settings.remove"), RowOp::Remove));
        }
        rows
    }

    fn automation_row_menu(&self, id: &str) -> Vec<MenuEntry> {
        let Some(item) = self
            .automation_rows()
            .into_iter()
            .find(|item| item.id == id)
        else {
            return Vec::new();
        };
        let target = RowTarget::Automation(id.to_owned());
        let toggle = tr(if item.enabled {
            "automations.disable"
        } else {
            "automations.enable"
        });
        vec![
            row(&target, &tr("settings.edit"), RowOp::Edit),
            row(&target, &tr("automations.run_now"), RowOp::RunNow),
            row(&target, &toggle, RowOp::Toggle),
            danger_row(&target, &tr("history.delete"), RowOp::Remove),
        ]
    }

    fn mcp_row_menu(&self, name: &str) -> Vec<MenuEntry> {
        let Some(item) = self
            .settings_ui()
            .mcp()
            .entries()
            .iter()
            .find(|item| item.name == name)
        else {
            return Vec::new();
        };
        let target = RowTarget::Mcp(name.to_owned());
        let toggle = tr(if item.enabled {
            "settings.disable"
        } else {
            "settings.enable"
        });
        vec![
            row(&target, &tr("settings.edit"), RowOp::Edit),
            disabled_unless(row(&target, &toggle, RowOp::Toggle), !item.blocked),
            danger_row(&target, &tr("settings.remove"), RowOp::Remove),
        ]
    }

    fn board_row_menu(&self, index: usize) -> Vec<MenuEntry> {
        let Some(path) = self.board_path_at(index) else {
            return Vec::new();
        };
        let Some(view) = self.board_view() else {
            return Vec::new();
        };
        let Some(card) = index
            .checked_sub(view.offset)
            .and_then(|at| view.rows.get(at))
        else {
            return Vec::new();
        };
        let target = RowTarget::Board(path.clone());
        let sleep = tr(if card.archived {
            "board.restore"
        } else if card.sleeping {
            "board.wake"
        } else {
            "board.sleep"
        });
        let open_in = self
            .open_in_apps()
            .into_iter()
            .map(|app| {
                entry(
                    &app.label,
                    MenuAction::OpenWorkspaceIn {
                        path: path.clone(),
                        app: app.id.clone(),
                    },
                )
            })
            .collect();
        vec![
            row(&target, &tr("board.open"), RowOp::Open),
            disabled_unless(
                row(&target, &tr("board.run_prompt"), RowOp::RunPrompt),
                !(view.prompt.before.trim().is_empty() && view.prompt.after.trim().is_empty()),
            ),
            MenuEntry {
                submenu: open_in,
                ..entry("Open in", MenuAction::OpenOpenInSubmenu)
            },
            after_separator(row(&target, &sleep, RowOp::Sleep)),
        ]
    }

    /// A card's ⋯ menu: the lanes it can move to (the single-press alternative to dragging it),
    /// then Open.
    fn dashboard_card_menu(&self, index: usize) -> Vec<MenuEntry> {
        let Some(card) = self.dashboard_cards().into_iter().nth(index) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        // An archived card stays where it is.
        if !card.archived {
            for item in self
                .context_menu_entries(&format!(
                    "{}{}",
                    crate::dashboard::LANE_MENU_PREFIX,
                    card.path
                ))
                .into_iter()
            {
                let label = match item.action {
                    MenuAction::MoveDashboardCard { lane, .. } => tr_args(
                        "ui_polish.move_to_lane",
                        &[(
                            "lane",
                            Arg::Str(&tr(&format!("dashboard.lane.{}", lane.key()))),
                        )],
                    ),
                    _ => item.label.clone(),
                };
                rows.push(MenuEntry { label, ..item });
            }
        }
        rows.push(after_separator(entry(
            &tr("board.open"),
            MenuAction::OpenDashboardCard(card.path),
        )));
        if let Some(first) = rows.first_mut() {
            first.separator_before = false;
        }
        rows
    }

    /// The choices of the filter or "New" button `key`.
    pub(super) fn pick_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let rows = match key {
            "history.filter.workspace" => {
                let current = self.history_workspace_filter();
                let mut rows = vec![choice(
                    tr("history.all_workspaces"),
                    Pick::HistoryWorkspace(None),
                    current.is_none(),
                )];
                for path in self.history_workspaces() {
                    let label = path
                        .trim_end_matches(['/', '\\'])
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or(&path)
                        .to_owned();
                    let checked = current == Some(path.as_str());
                    rows.push(choice(label, Pick::HistoryWorkspace(Some(path)), checked));
                }
                rows
            }
            "history.filter.model" => {
                let current = self.history_model_filter();
                let mut rows = vec![choice(
                    tr("history.all_models"),
                    Pick::HistoryModel(None),
                    current.is_none(),
                )];
                for model in self.history_models() {
                    let checked = current == Some(model.as_str());
                    rows.push(choice(
                        model.clone(),
                        Pick::HistoryModel(Some(model)),
                        checked,
                    ));
                }
                rows
            }
            "history.filter.range" => HistoryRange::ALL
                .into_iter()
                .map(|range| {
                    choice(
                        tr_source(range.label()),
                        Pick::HistoryRange(range),
                        self.history_range() == range,
                    )
                })
                .collect(),
            "skills.filter" => [SkillFilter::All, SkillFilter::Skills, SkillFilter::Commands]
                .into_iter()
                .map(|filter| {
                    choice(
                        tr_source(filter.label()),
                        Pick::Skills(filter),
                        self.skills_filter() == filter,
                    )
                })
                .collect(),
            "page.skills.new" => vec![
                choice(
                    tr("skills.new_skill"),
                    Pick::NewSkill(SkillKind::Skill),
                    false,
                ),
                choice(
                    tr("skills.new_command"),
                    Pick::NewSkill(SkillKind::Command),
                    false,
                ),
                after_separator(choice(
                    tr("settings_a.skills.install_link"),
                    Pick::InstallSkill,
                    false,
                )),
            ],
            _ => return self.editor_pick_entries(key),
        };
        Some(rows)
    }

    /// The choices of a picker inside an editor dialog.
    fn editor_pick_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let rows = match key {
            "automations.editor.agent.value" => {
                let current = self.automation_editor_agent();
                self.automation_agent_options()
                    .into_iter()
                    .map(|(id, label)| {
                        let checked = id == current;
                        choice(label, Pick::AutomationAgent(id), checked)
                    })
                    .collect()
            }
            "automations.editor.timezone.value" => {
                let current = self.automation_editor_timezone();
                self.automation_zone_options()
                    .into_iter()
                    .map(|zone| {
                        let checked = zone == current;
                        choice(zone.clone(), Pick::AutomationZone(zone), checked)
                    })
                    .collect()
            }
            "quick.edit.agent_id" => {
                let (current, _, _) = self.quick_editor_preset()?;
                self.quick_agent_options()
                    .into_iter()
                    .map(|(id, name)| {
                        let checked = id == self.quick_preset_agent(&current);
                        choice(name, Pick::PresetAgent(id), checked)
                    })
                    .collect()
            }
            "quick.edit.model" => {
                let (_, current, _) = self.quick_editor_preset()?;
                self.quick_editor_model_options()
                    .into_iter()
                    .map(|model| {
                        let label = if model.is_empty() {
                            tr("chat_agents.ux.preset.permission_saved")
                        } else {
                            model.clone()
                        };
                        let checked = model == current;
                        choice(label, Pick::PresetModel(model), checked)
                    })
                    .collect()
            }
            "quick.edit.permission" => {
                let (_, _, current) = self.quick_editor_preset()?;
                self.quick_editor_permission_options()
                    .into_iter()
                    .map(|mode| {
                        choice(
                            tr(permission_id(mode)),
                            Pick::PresetPermission(mode),
                            mode == current,
                        )
                    })
                    .collect()
            }
            "quick.agent" => {
                let current = self.quick_manage_view()?.agent;
                let mut rows = vec![choice(
                    tr("quick.agent_default"),
                    Pick::QuickAgent(String::new()),
                    current.is_empty(),
                )];
                rows.extend(self.quick_agent_options().into_iter().map(|(id, name)| {
                    let checked = id == current;
                    choice(name, Pick::QuickAgent(id), checked)
                }));
                rows
            }
            _ => return None,
        };
        Some(rows)
    }

    pub(super) fn run_pick(&mut self, pick: Pick) {
        match pick {
            Pick::HistoryWorkspace(path) => self.history_set_workspace(path),
            Pick::HistoryModel(model) => self.history_set_model(model),
            Pick::HistoryRange(range) => self.history_set_range(range),
            Pick::Skills(filter) => self.skills_set_filter(filter),
            Pick::NewSkill(kind) => {
                self.skills_new(kind);
            }
            Pick::InstallSkill => self.skills_install_open(),
            Pick::AutomationAgent(id) => self.automation_editor_set_agent(&id),
            Pick::AutomationZone(zone) => self.automation_editor_set_timezone(&zone),
            Pick::PresetAgent(id) => self.quick_editor_set_agent(&id),
            Pick::PresetModel(model) => self.quick_editor_set_model(&model),
            Pick::PresetPermission(mode) => self.quick_editor_set_permission(mode),
            Pick::QuickAgent(id) => self.quick_manage_set_agent(&id),
        }
    }

    /// Run a row menu command.
    pub(super) fn run_row_action(&mut self, target: RowTarget, op: RowOp) {
        match target {
            RowTarget::History(id) => self.run_history_row(&id, op),
            RowTarget::Skill(path) => self.run_skill_row(&path, op),
            RowTarget::Automation(id) => match op {
                RowOp::Edit => self.automation_editor_open_edit(&id),
                RowOp::RunNow => self.run_automation_now(&id),
                RowOp::Toggle => self.toggle_automation_enabled(&id),
                RowOp::Remove => self.automation_request_delete(&id),
                _ => {}
            },
            RowTarget::Mcp(name) => match op {
                RowOp::Edit => self.mcp_form_open(Some(&name)),
                RowOp::Toggle => {
                    let enable = self
                        .settings_ui()
                        .mcp()
                        .entries()
                        .iter()
                        .any(|item| item.name == name && !item.enabled);
                    self.mcp_set_enabled(&name, enable);
                }
                RowOp::Remove => self.ask_remove(
                    ConfirmKind::RemoveMcpServer { name: name.clone() },
                    "ui_polish.confirm.remove_mcp.title",
                    "ui_polish.confirm.remove_mcp.body",
                    &name,
                ),
                _ => {}
            },
            RowTarget::Account(id) => match op {
                RowOp::Edit => {
                    self.accounts_edit_profile(&id);
                    self.settings_disclose(ACCOUNT_FORM);
                }
                RowOp::Remove => {
                    let name = self
                        .accounts_view()
                        .into_iter()
                        .find(|profile| profile.id == id)
                        .map_or_else(|| id.clone(), |profile| profile.name);
                    self.ask_remove(
                        ConfirmKind::RemoveAccount { id },
                        "ui_polish.confirm.remove_account.title",
                        "ui_polish.confirm.remove_account.body",
                        &name,
                    );
                }
                _ => {}
            },
            RowTarget::CliAccount(kind, id) => {
                if op == RowOp::Remove {
                    let name = self
                        .cli_accounts_view(kind)
                        .into_iter()
                        .find(|account| account.id == id)
                        .map_or_else(|| id.clone(), |account| account.name);
                    self.ask_remove(
                        ConfirmKind::RemoveCliAccount { kind, id },
                        "ui_polish.confirm.remove_account.title",
                        "ui_polish.confirm.remove_cli_account.body",
                        &name,
                    );
                }
            }
            RowTarget::Board(path) => {
                self.board_select_path(&path);
                match op {
                    RowOp::Open => self.board_open_path(&path),
                    RowOp::RunPrompt => self.board_run_prompt_path(&path),
                    RowOp::Sleep => self.board_sleep_path(&path),
                    _ => {}
                }
            }
        }
    }

    fn run_history_row(&mut self, id: &str, op: RowOp) {
        match op {
            RowOp::Open => self.history_open(id),
            RowOp::Fork => {
                self.history_fork(id);
            }
            RowOp::Export => {
                self.history_export(id);
            }
            RowOp::Remove => self.history_delete(id),
            RowOp::Rename => {
                if let Some(index) = self.chats.session_position(id) {
                    self.open_confirm_rename_session(index);
                }
            }
            RowOp::CopyTitle => {
                if let Some(index) = self.chats.session_position(id) {
                    self.run_menu_action(MenuAction::CopySessionTitle(index));
                }
            }
            _ => {}
        }
    }

    fn run_skill_row(&mut self, path: &str, op: RowOp) {
        match op {
            RowOp::Open => {
                self.skills_open_path(path);
            }
            RowOp::Toggle => self.skills_toggle_path(path),
            RowOp::Share => {
                self.skills_share_path(path);
            }
            RowOp::Reveal => {
                super::file_ops::reveal_in_file_manager(Path::new(path));
            }
            RowOp::Remove => {
                let name = self
                    .skills_all()
                    .into_iter()
                    .find(|item| item.path.to_string_lossy() == path)
                    .map_or_else(|| path.to_owned(), |item| item.name);
                self.ask_remove(
                    ConfirmKind::RemoveSkill {
                        path: path.to_owned(),
                    },
                    "ui_polish.confirm.remove_skill.title",
                    "ui_polish.confirm.remove_skill.body",
                    &name,
                );
            }
            _ => {}
        }
    }

    /// Ask before removing `name`; focus starts on Cancel.
    fn ask_remove(&mut self, kind: ConfirmKind, title: &str, body: &str, name: &str) {
        self.set_confirm(ConfirmState {
            kind,
            title: tr(title),
            body: tr_args(body, &[("name", Arg::Str(name))]),
            confirm_label: tr("settings.remove"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }
}
