//! Default model, permission and reasoning of new chats.

use super::*;
use crate::view::settings::rows::settings_switch_row_ex;

/// The sandbox choices; running unasked inside it is offered only where it can be enforced.
fn sandbox_choices(state: &State) -> Vec<(&'static str, &'static str, (Level, bool))> {
    let mut choices = vec![
        ("chat_agents.sandbox.off", "off", (Level::Off, false)),
        (
            "chat_agents.sandbox.workspace",
            "workspace",
            (Level::Workspace, false),
        ),
        (
            "chat_agents.sandbox.offline",
            "offline",
            (Level::Offline, false),
        ),
    ];
    if state.command_sandbox_offers_leave() {
        choices.push(("chat_agents.sandbox.leave", "leave", (Level::Offline, true)));
    }
    choices
}

/// The command sandbox and, where it applies, the hosts it still reaches.
fn sandbox_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = Vec::new();
    rows.push(anchored(
        state,
        kp,
        "command-sandbox",
        settings_toggle_row(
            state,
            cols,
            "chat_agents.sandbox.title",
            state.command_sandbox_explanation(),
            &choice_options(state.command_sandbox_choice(), &sandbox_choices(state)),
            kp,
            State::set_command_sandbox_choice,
        ),
    ));
    if state.command_sandbox_takes_hosts() {
        rows.push(anchored(
            state,
            kp,
            "command-sandbox-hosts",
            settings_action_row(
                cols,
                "chat_agents.sandbox.hosts",
                "chat_agents.sandbox.hosts_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::SandboxHosts,
                        "crates.io, *.github.com", // i18n-ignore
                        232.0_f32.min(cols.content_w - 8.0),
                    ),
                    action_button(
                        state,
                        kp,
                        "sandbox.hosts.save",
                        "settings.save",
                        State::save_sandbox_hosts,
                    ),
                ],
            ),
        ));
    }
    rows
}

/// Model, reasoning effort, mode and approval policy for new chats.
pub(in super::super) fn chat_defaults_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let model = if state.has_connection() {
        format!("{} · {}", state.provider_label(), state.model_label())
    } else {
        crate::view::i18n::tr("sidebar_home.connect.none")
    };
    // The efforts the current model accepts (all of them when no model is selected).
    let efforts: Vec<lumen_provider::Effort> = state.selected_model().map_or_else(
        || lumen_provider::Effort::ALL.to_vec(),
        |spec| {
            lumen_provider::Effort::ALL
                .into_iter()
                .filter(|effort| spec.efforts.contains(effort))
                .collect()
        },
    );
    let mut rows = vec![
        settings_group_marker_desc(
            "settings.defaults",
            "settings.model_reasoning_effort_mode_and_approval_for_new_chats",
        ),
        anchored(
            state,
            kp,
            "model",
            settings_picker_row(
                state,
                cols,
                "settings.model",
                "settings.agent_model_hint",
                &model,
                &format!("{kp}settings.agent.model"),
                |s| {
                    s.set_picker(PickerKind::Models);
                },
            ),
        ),
        anchored(
            state,
            kp,
            "effort",
            settings_select_row(
                state,
                cols,
                "settings.reasoning_effort",
                "settings.agent_effort_hint",
                &choice_options(
                    settings.effort,
                    &efforts
                        .iter()
                        .map(|&effort| (effort.label(), effort.as_str(), effort))
                        .collect::<Vec<_>>(),
                ),
                "effort",
                kp,
                State::select_effort,
            ),
        ),
        anchored(
            state,
            kp,
            "mode",
            settings_toggle_row_locked(
                state,
                cols,
                "settings.mode",
                match settings.mode {
                    HarnessMode::Plan => "picker.mode.plan_desc",
                    HarnessMode::Build => match settings.approval_mode {
                        ApprovalMode::Ask => "picker.mode.build_desc",
                        ApprovalMode::Auto => "picker.mode.build_desc_auto",
                        ApprovalMode::Deny => "picker.mode.build_desc_deny",
                    },
                    HarnessMode::AcceptEdits => "picker.mode.accept_edits_desc",
                    HarnessMode::Full => "picker.mode.full_desc",
                },
                &choice_options(
                    settings.mode,
                    &[
                        ("picker.mode.plan", "settings.mode.plan", HarnessMode::Plan),
                        (
                            "picker.mode.build",
                            "settings.mode.build",
                            HarnessMode::Build,
                        ),
                        (
                            "picker.mode.accept_edits",
                            "settings.mode.accept_edits",
                            HarnessMode::AcceptEdits,
                        ),
                        ("picker.mode.full", "settings.mode.full", HarnessMode::Full),
                    ],
                ),
                kp,
                State::select_mode,
                &[
                    HarnessMode::Plan,
                    HarnessMode::Build,
                    HarnessMode::AcceptEdits,
                    HarnessMode::Full,
                ]
                .map(|mode| state.mode_lock(mode).is_some()),
            ),
        ),
        anchored(
            state,
            kp,
            "approval",
            settings_toggle_row(
                state,
                cols,
                "settings.approval_policy",
                match settings.approval_mode {
                    ApprovalMode::Ask => "picker.mode.build_desc",
                    ApprovalMode::Auto => "picker.mode.build_desc_auto",
                    ApprovalMode::Deny => "picker.mode.build_desc_deny",
                },
                &choice_options(
                    settings.approval_mode,
                    &[
                        (
                            "permission.approval.auto",
                            "settings.approval.auto",
                            ApprovalMode::Auto,
                        ),
                        (
                            "permission.approval.ask",
                            "settings.approval.ask",
                            ApprovalMode::Ask,
                        ),
                        (
                            "permission.approval.deny",
                            "settings.approval.deny",
                            ApprovalMode::Deny,
                        ),
                    ],
                ),
                kp,
                State::set_approval_mode,
            ),
        ),
    ];
    rows.push(anchored(
        state,
        kp,
        "keepawake",
        settings_toggle_row(
            state,
            SettingsCols {
                small: true,
                ..cols
            },
            "settings.keep_computer_awake",
            "settings.agent_mode_prevents_idle_sleep_while_agents_work_keep_the_lid_op",
            &choice_options(
                settings.keepawake_mode,
                &[
                    (
                        "settings.on",
                        "settings.awake.always",
                        KeepAwakeMode::Always,
                    ),
                    ("settings.agent", "settings.awake.busy", KeepAwakeMode::Busy),
                    ("settings.off", "settings.awake.off", KeepAwakeMode::Off),
                ],
            ),
            kp,
            State::set_keepawake_mode,
        ),
    ));
    rows.extend(sandbox_rows(state, cols, kp));
    rows.push(anchored(
        state,
        kp,
        "web-search",
        settings_switch_row_ex(
            state,
            cols,
            None,
            "chat_agents.web_search.title",
            "chat_agents.web_search.desc",
            state.web_search_on(),
            &format!("{kp}settings.web-search"),
            state.web_search_locked(),
            State::set_web_search,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "subagent-budget",
        settings_select_row(
            state,
            cols,
            "chat_agents.subagent.budget_title",
            "chat_agents.subagent.budget_desc",
            &choice_options(
                state.subagent_token_budget(),
                &[
                    ("chat_agents.subagent.budget_off", "0", 0),
                    ("chat_agents.subagent.budget_50k", "50000", 50_000),
                    ("chat_agents.subagent.budget_200k", "200000", 200_000),
                    ("chat_agents.subagent.budget_500k", "500000", 500_000),
                    ("chat_agents.subagent.budget_1m", "1000000", 1_000_000),
                ],
            ),
            "subagent-budget",
            kp,
            State::set_subagent_token_budget,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "subagent-parallel",
        settings_select_row(
            state,
            cols,
            "chat_agents.subagent.parallel_title",
            "chat_agents.subagent.parallel_desc",
            &choice_options(
                state.subagent_parallel(),
                &[
                    ("chat_agents.subagent.parallel_1", "1", 1),
                    ("chat_agents.subagent.parallel_2", "2", 2),
                    ("chat_agents.subagent.parallel_4", "4", 4),
                    ("chat_agents.subagent.parallel_8", "8", 8),
                ],
            ),
            "subagent-parallel",
            kp,
            State::set_subagent_parallel,
        ),
    ));
    rows
}
