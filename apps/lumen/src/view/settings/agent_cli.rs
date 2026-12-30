//! Agents block of the Chat & agent pane: which CLI new agents start as, the permission each one
//! launches with, folder trust and chat resume. Each row drives `lumen_state::PanePrefs`.

use crate::view::settings::surface_tiles::surface_tiles_row;
use lumen_state::{AGENT_CLIS, AgentPermission, supports_permission};

use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_select_row, settings_switch_row,
};

/// One choice in a per-agent select.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentChoice {
    /// Follow the "all agents" permission.
    Inherit,
    Mode(AgentPermission),
    Off,
}

const SELECT_IDS: [&str; 47] = [
    "agent_cli_0",
    "agent_cli_1",
    "agent_cli_2",
    "agent_cli_3",
    "agent_cli_4",
    "agent_cli_5",
    "agent_cli_6",
    "agent_cli_7",
    "agent_cli_8",
    "agent_cli_9",
    "agent_cli_10",
    "agent_cli_11",
    "agent_cli_12",
    "agent_cli_13",
    "agent_cli_14",
    "agent_cli_15",
    "agent_cli_16",
    "agent_cli_17",
    "agent_cli_18",
    "agent_cli_19",
    "agent_cli_20",
    "agent_cli_21",
    "agent_cli_22",
    "agent_cli_23",
    "agent_cli_24",
    "agent_cli_25",
    "agent_cli_26",
    "agent_cli_27",
    "agent_cli_28",
    "agent_cli_29",
    "agent_cli_30",
    "agent_cli_31",
    "agent_cli_32",
    "agent_cli_33",
    "agent_cli_34",
    "agent_cli_35",
    "agent_cli_36",
    "agent_cli_37",
    "agent_cli_38",
    "agent_cli_39",
    "agent_cli_40",
    "agent_cli_41",
    "agent_cli_42",
    "agent_cli_43",
    "agent_cli_44",
    "agent_cli_45",
    "agent_cli_46",
];

/// Idle windows the "Sleep after" select offers: label, catalog key, minutes.
const HIBERNATE_STEPS: [(&str, &str, u32); 6] = [
    ("5 minutes", "settings.agents.hibernate.5", 5),
    ("15 minutes", "settings.agents.hibernate.15", 15),
    ("30 minutes", "settings.agents.hibernate.30", 30),
    ("1 hour", "settings.agents.hibernate.60", 60),
    ("2 hours", "settings.agents.hibernate.120", 120),
    ("4 hours", "settings.agents.hibernate.240", 240),
];

const fn mode_label(mode: AgentPermission) -> &'static str {
    match mode {
        AgentPermission::Ask => "permission.approval.ask",
        AgentPermission::Auto => "picker.mode.accept_edits",
        AgentPermission::Full => "picker.mode.full",
    }
}

fn mode_key(mode: AgentPermission) -> &'static str {
    match mode {
        AgentPermission::Ask => "settings.agents.perm.ask",
        AgentPermission::Auto => "settings.agents.perm.auto",
        AgentPermission::Full => "settings.agents.perm.full",
    }
}

fn apply_default_agent(state: &mut State, id: &'static str) {
    state.set_default_agent(id);
}

fn apply_all_permission(state: &mut State, mode: AgentPermission) {
    state.set_agent_permission_default(mode);
}

fn apply_agent_choice(state: &mut State, (index, choice): (usize, AgentChoice)) {
    let Some(spec) = AGENT_CLIS.get(index) else {
        return;
    };
    match choice {
        AgentChoice::Off => state.set_agent_enabled(spec.id, false),
        AgentChoice::Inherit => {
            state.set_agent_enabled(spec.id, true);
            let default = state.pane_prefs().permission;
            state.set_agent_permission_override(spec.id, default);
        }
        AgentChoice::Mode(mode) => {
            state.set_agent_enabled(spec.id, true);
            state.set_agent_permission_override(spec.id, mode);
        }
    }
}

pub(in crate::view) fn agent_cli_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.pane_prefs();
    let installed: Vec<(usize, &lumen_state::AgentCli)> = state
        .agent_clis()
        .iter()
        .enumerate()
        .filter(|(_, cli)| cli.status.installed())
        .collect();
    let mut default_options: Vec<(&str, &str, bool, &'static str)> = vec![(
        "Auto",
        "settings.agents.default.auto",
        prefs.default_agent.is_empty()
            || !installed.iter().any(|(_, c)| c.id == prefs.default_agent),
        "",
    )];
    let keys: Vec<String> = installed
        .iter()
        .map(|(_, cli)| format!("settings.agents.default.{}", cli.id))
        .collect();
    for ((_, cli), key) in installed.iter().zip(&keys) {
        if prefs.agent_enabled(cli.id) {
            default_options.push((
                cli.name,
                key.as_str(),
                prefs.default_agent == cli.id,
                cli.id,
            ));
        }
    }
    let all_options: Vec<(&str, &str, bool, AgentPermission)> = AgentPermission::ALL
        .into_iter()
        .map(|mode| {
            (
                mode_label(mode),
                mode_key(mode),
                prefs.permission == mode,
                mode,
            )
        })
        .collect();

    // The reference order: surface tiles, the New agents group (default agent and permissions),
    // the detection catalog, then Lumen's chat defaults and the other agent groups.
    let mut rows = vec![
        settings_group_marker_desc("Open agents as", "settings_a.surface.group_desc"),
        anchored(
            state,
            kp,
            "agents-surface",
            surface_tiles_row(state, cols, kp),
        ),
        settings_group_marker_desc("New agents", "settings_a.agents.new_agents_desc"),
        anchored(
            state,
            kp,
            "agents-default",
            settings_select_row(
                state,
                cols,
                "Default agent",
                "",
                &default_options,
                "agent_default",
                kp,
                apply_default_agent,
            ),
        ),
        anchored(
            state,
            kp,
            "agents-permission",
            settings_select_row(
                state,
                cols,
                "permission.terminal.title",
                "permission.terminal.desc",
                &all_options,
                "agent_permission",
                kp,
                apply_all_permission,
            ),
        ),
    ];
    rows.extend(installed_agent_rows(state, cols, kp, installed));
    rows.extend(super::agent::chat_defaults_rows(state, cols, kp));
    push_agent_run_rows(&mut rows, state, cols, kp);
    rows
}

/// The detection catalog: a permission choice per installed agent, with Refresh.
fn installed_agent_rows(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    installed: Vec<(usize, &crate::state::AgentCli)>,
) -> Vec<El> {
    let prefs = state.pane_prefs();
    let mut rows = Vec::new();
    // The detection catalog: a bare card with the empty message and Refresh, or the installed
    // agents above the Refresh row. `agents-cli` is the "Choose per agent" scroll target.
    let refresh = |state: &State, kp: &str| {
        action_button(state, kp, "agents.detect", "Refresh", |s: &mut State| {
            s.refresh_agent_clis();
        })
    };
    if installed.is_empty() {
        rows.push(settings_group_marker(""));
        rows.push(anchored(
            state,
            kp,
            "agents-cli",
            settings_action_row(
                cols,
                "No agents detected.",
                "If one is installed, the probe may have timed out.",
                vec![refresh(state, kp)],
            ),
        ));
    } else {
        rows.push(settings_group_marker_desc(
            "Installed",
            "Agent command-line tools found on PATH, and what each may do without asking.",
        ));
        let mut first = true;
        for (index, cli) in installed {
            let enabled = prefs.agent_enabled(cli.id);
            let overridden = prefs.permission_overrides.get(cli.id).copied();
            let mut options: Vec<(&str, &str, bool, (usize, AgentChoice))> = vec![(
                "Default",
                "settings.agents.row.inherit",
                enabled && overridden.is_none(),
                (index, AgentChoice::Inherit),
            )];
            for mode in AgentPermission::ALL {
                if supports_permission(cli.id, mode) {
                    options.push((
                        mode_label(mode),
                        mode_key(mode),
                        enabled && overridden == Some(mode),
                        (index, AgentChoice::Mode(mode)),
                    ));
                }
            }
            options.push((
                "Turned off",
                "settings.agents.row.off",
                !enabled,
                (index, AgentChoice::Off),
            ));
            let detail = match (cli.status.version(), cli.status.path()) {
                (Some(version), Some(path)) => format!("{version} · {path}"),
                (None, Some(path)) => path.to_owned(),
                _ => String::new(),
            };
            let row = settings_select_row(
                state,
                cols,
                cli.name,
                &detail,
                &options,
                SELECT_IDS.get(index).copied().unwrap_or("agent_cli_x"),
                kp,
                apply_agent_choice,
            );
            rows.push(if first {
                first = false;
                anchored(state, kp, "agents-cli", row)
            } else {
                row
            });
        }
        rows.push(settings_action_row(
            cols,
            "Detect again",
            "Look for agent CLIs on PATH once more.",
            vec![refresh(state, kp)],
        ));
    }
    rows
}

/// How agents run on this computer: trust, sleep, updates, status and resuming.
fn push_agent_run_rows(rows: &mut Vec<El>, state: &State, cols: SettingsCols, kp: &str) {
    let prefs = state.pane_prefs();
    let hibernate_options: Vec<(&str, &str, bool, u32)> = HIBERNATE_STEPS
        .iter()
        .map(|&(label, key, minutes)| {
            (label, key, prefs.hibernate_idle_minutes == minutes, minutes)
        })
        .collect();
    rows.push(settings_group_marker("This computer"));
    rows.extend([
        anchored(
            state,
            kp,
            "agents-trust",
            settings_switch_row(
                state,
                cols,
                "Automatically trust folders",
                "Mark the folder as trusted before an agent with a trust prompt starts (Claude, Codex, Cursor, Copilot, Qoder, Qwen Code, Kimi, Antigravity), so it cannot swallow the prompt. Lumen edits that agent’s config file and keeps a .lumen-backup copy of it.",
                prefs.trust_folders,
                &format!("{kp}settings.agents.trust"),
                State::set_trust_folders,
            ),
        ),
        anchored(
            state,
            kp,
            "agents-hibernate",
            settings_switch_row(
                state,
                cols,
                "Put idle agents to sleep",
                "Stop a finished agent in a background terminal tab once it has been quiet, and resume the same conversation when you open the tab. Works for Claude and Codex; the tab you are looking at never sleeps.",
                prefs.hibernate_agents,
                &format!("{kp}settings.agents.hibernate"),
                State::set_hibernate_agents,
            ),
        ),
        anchored(
            state,
            kp,
            "agents-hibernate-after",
            settings_select_row(
                state,
                cols,
                "Sleep after",
                "How long a finished agent has to be quiet before its tab sleeps.",
                &hibernate_options,
                "agent_hibernate_after",
                kp,
                State::set_hibernate_idle_minutes,
            ),
        ),
        anchored(
            state,
            kp,
            "agents-update-check",
            settings_switch_row(
                state,
                cols,
                "Check for agent updates",
                "Once a day, look up the newest release of each installed agent and say when one is out. Updating always asks first and shows the command.",
                prefs.check_agent_updates,
                &format!("{kp}settings.agents.update_check"),
                State::set_check_agent_updates,
            ),
        ),
    ]);
    rows.push(settings_group_marker_desc(
        "Status",
        "Live agent state from hooks, OSC 7501 and window titles.",
    ));
    rows.push(anchored(
        state,
        kp,
        "agents-status-hooks",
        settings_switch_row(
            state,
            cols,
            "Agent status hooks",
            "Install Lumen’s hook in each agent CLI config after one consent dialog. Feeds sidebar dots, notifications and the attention pill.",
            state.agent_status_hooks_enabled(),
            &format!("{kp}settings.agents.status_hooks"),
            State::agent_status_toggle_hooks,
        ),
    ));
    rows.push(settings_group_marker_desc(
        "Chats",
        "How running chats resume after a restart or usage limit.",
    ));
    rows.push(anchored(
        state,
        kp,
        "chats-resume",
        settings_switch_row(
            state,
            cols,
            "Resume running chats on restart",
            "A reply that was cut off by closing the app is requested again when Lumen starts.",
            prefs.resume_running_chats,
            &format!("{kp}settings.chats.resume"),
            State::set_resume_running_chats,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "chats-limit",
        settings_switch_row(
            state,
            cols,
            "Continue when usage limits reset",
            "After a rate or usage limit, send \u{201c}continue\u{201d} by itself once the provider says it has lifted.",
            prefs.continue_after_limit,
            &format!("{kp}settings.chats.limit"),
            State::set_continue_after_limit,
        ),
    ));
}
