//! Orchestration pane: concurrency limits, retries, timeouts, default agents, gates and the
//! coordinator prompt. Every control writes `<data>/orchestration/config.json` through State.

use crate::state::{OrchestrationNumber, OrchestrationRole, SettingsField};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row,
};

fn step_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    id: &str,
    title: &str,
    description: String,
    field: OrchestrationNumber,
) -> El {
    settings_action_row(
        cols,
        tr(title).as_str(),
        description.as_str(),
        vec![
            action_button(
                state,
                kp,
                &format!("orch.{id}.down"),
                "settings.orchestration_minus",
                move |s| {
                    s.orchestration_step(field, -1);
                },
            ),
            action_button(
                state,
                kp,
                &format!("orch.{id}.up"),
                "settings.orchestration_plus",
                move |s| {
                    s.orchestration_step(field, 1);
                },
            ),
        ],
    )
}

fn agent_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    role: OrchestrationRole,
    description: String,
) -> El {
    let title = match role {
        OrchestrationRole::Coordinator => tr("settings.orchestration_role_coordinator"),
        OrchestrationRole::Worker => tr("settings.orchestration_role_worker"),
        OrchestrationRole::Reviewer => tr("settings.orchestration_role_reviewer"),
    };
    settings_action_row(
        cols,
        title.as_str(),
        description.as_str(),
        vec![action_button(
            state,
            kp,
            &format!("orch.agent.{}", role.id()),
            "settings.orchestration_change_agent",
            move |s| {
                s.orchestration_cycle_agent(role, 1);
            },
        )],
    )
}

fn agent_summary(config: &crate::state::OrchestrationAgentConfig) -> String {
    if config.program.trim().is_empty() {
        return tr("settings.orchestration_agent_unset");
    }
    if config.args.is_empty() {
        config.program.clone()
    } else {
        format!("{} {}", config.program, config.args.join(" "))
    }
}

pub(super) fn orchestration_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let config = state.orchestration_config();
    let runs = state.orchestration_runs();
    let concurrency = format!(
        "{} {}",
        tr("settings.orchestration_concurrency_desc"),
        config.max_concurrent
    );
    let retries = format!(
        "{} {}",
        tr("settings.orchestration_retries_desc"),
        config.max_retries
    );
    let timeout = format!(
        "{} {}s",
        tr("settings.orchestration_timeout_desc"),
        config.timeout_secs
    );
    let depth = format!(
        "{} {}",
        tr("settings.orchestration_depth_desc"),
        config.max_worker_depth
    );
    let mut rows = vec![
        settings_group_marker_desc(
            "settings.orchestration_runtime",
            "settings.orchestration_runtime_desc",
        ),
        anchored(
            state,
            kp,
            "orchestration-parallel",
            step_row(
                state,
                cols,
                kp,
                "concurrency",
                "settings.orchestration_concurrency",
                concurrency,
                OrchestrationNumber::Concurrency,
            ),
        ),
        step_row(
            state,
            cols,
            kp,
            "retries",
            "settings.orchestration_retries",
            retries,
            OrchestrationNumber::Retries,
        ),
        step_row(
            state,
            cols,
            kp,
            "timeout",
            "settings.orchestration_timeout",
            timeout,
            OrchestrationNumber::Timeout,
        ),
        step_row(
            state,
            cols,
            kp,
            "depth",
            "settings.orchestration_depth",
            depth,
            OrchestrationNumber::Depth,
        ),
        settings_group_marker_desc(
            "settings.orchestration_agents",
            "settings.orchestration_agents_desc",
        ),
    ];
    for role in OrchestrationRole::ALL {
        let description = format!(
            "{} {}",
            tr("settings.orchestration_agent_current"),
            agent_summary(config.agent(role))
        );
        rows.push(agent_row(state, cols, kp, role, description));
    }
    rows.push(settings_group_marker_desc(
        "settings.orchestration_gates",
        "settings.orchestration_gates_desc",
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.orchestration_tests_gate",
        &format!(
            "{} {}",
            tr("settings.orchestration_tests_gate_desc"),
            config.test_command.join(" ")
        ),
        config.default_tests_gate,
        &format!("{kp}settings.orch.tests"),
        |s, on| s.orchestration_set_tests_gate(on),
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.orchestration_review_gate",
        "settings.orchestration_review_gate_desc",
        config.default_review_gate,
        &format!("{kp}settings.orch.review"),
        |s, on| s.orchestration_set_review_gate(on),
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.orchestration_auto_release",
        "settings.orchestration_auto_release_desc",
        config.worker_auto_release,
        &format!("{kp}settings.orch.release"),
        |s, on| s.orchestration_set_auto_release(on),
    ));
    rows.push(settings_group_marker_desc(
        "settings.orchestration_prompt",
        "settings.orchestration_prompt_desc",
    ));
    let field_w = (cols.content_w * 0.55).clamp(160.0, 320.0).round();
    rows.push(settings_info_row(
        tr("settings.orchestration_prompt_current").as_str(),
        config.coordinator_prompt.clone(),
    ));
    rows.push(settings_action_row(
        cols,
        tr("settings.orchestration_prompt_row").as_str(),
        tr("settings.orchestration_prompt_row_desc").as_str(),
        vec![
            text_field(
                state,
                kp,
                SettingsField::OrchestrationPrompt,
                "settings.orchestration_prompt_placeholder",
                field_w,
            ),
            action_button(
                state,
                kp,
                "orch.prompt.save",
                "settings.orchestration_save",
                |s| {
                    let prompt = s
                        .settings_ui()
                        .text(SettingsField::OrchestrationPrompt)
                        .to_owned();
                    s.orchestration_set_prompt(&prompt);
                },
            ),
        ],
    ));
    rows.push(settings_group_marker_desc(
        "settings.orchestration_dashboard",
        "settings.orchestration_dashboard_desc",
    ));
    rows.push(settings_action_row(
        cols,
        tr("settings.orchestration_open").as_str(),
        &format!("{} {}", tr("settings.orchestration_runs_desc"), runs.len()),
        vec![action_button(
            state,
            kp,
            "orch.open",
            "settings.orchestration_open_graph",
            |s| {
                s.open_orchestration_page();
            },
        )],
    ));
    rows.push(settings_action_row(
        cols,
        tr("settings.orchestration_recover").as_str(),
        tr("settings.orchestration_recover_desc").as_str(),
        vec![action_button(
            state,
            kp,
            "orch.recover",
            "settings.orchestration_recover_button",
            |s| {
                s.orchestration_recover();
            },
        )],
    ));
    rows.push(settings_group_marker_desc(
        "settings.orchestration_cli",
        "settings.orchestration_cli_desc",
    ));
    rows.push(settings_info_row(
        tr("settings.orchestration_cli_agents").as_str(),
        "lumen orchestrate send --to coordinator --subject \"...\" --body \"...\"\nlumen orchestrate inbox --agent <task>\nlumen orchestrate status\nlumen orchestrate done --task <task> --status ok --summary \"...\"".to_owned(),
    ));
    rows.push(settings_info_row(
        tr("settings.orchestration_cli_service").as_str(),
        "lumen orchestrate serve --port 47823\nlumen orchestrate mcp".to_owned(),
    ));
    rows
}
