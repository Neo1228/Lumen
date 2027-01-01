//! Orchestration pane: concurrency limits, retries, timeouts, default agents, gates and the
//! coordinator prompt. Every control writes `<data>/orchestration/config.json` through State.

use crate::icons::{self, AppIcon};
use crate::state::{
    ORCHESTRATION_STARTERS, OrchestrationConfig, OrchestrationNumber, OrchestrationRole,
    SettingsField, orchestration_usd,
};
use crate::theme_tokens::HAIRLINE;
use crate::theme_tokens::{SPACE_XL, SPACE_MD};
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, control_fill, text_field};
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{DESC_LINE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX};
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_bare_group_marker_desc,
    settings_group_marker, settings_group_marker_desc, settings_info_row, settings_switch_row,
};
use crate::view::text::{text_width_px_weight, wrap_to_width};
use crate::view::theme::{FS_EMPHASIS, ICON_LG, ICON_MD, ICON_XL, RADIUS_MD, RADIUS_SM, SPACE_SM, SPACE_LG, SPACE_XS};
use crate::view::theme::{control_border, fg_text, muted, over, red, select_fill, wash};
use crate::view::widgets::{fixed_label, fixed_label_medium, is_hovered};
use crate::view::theme::{FS_BODY, FS_SMALL, LINE_H_BODY, LINE_H_SMALL};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE};
use crate::view::theme::FS_CAPTION;
use crate::view::theme::RADIUS_PILL;

/// Skill setup card: icon tile, status pill, error, description, action.
const SKILL_PAD_Y_PX: f32 = SPACE_XL;
const SKILL_TOP_PX: f32 = 5.0;
const SKILL_TILE_PX: f32 = 40.0;
const SKILL_GAP_PX: f32 = SPACE_XL;
const SKILL_TITLE_FS_PX: f32 = FS_EMPHASIS;
const PILL_H_PX: f32 = CONTROL_COMPACT;
const SKILL_ERROR_LINE_PX: f32 = LINE_H_SMALL;
const SKILL_DESC_FS_PX: f32 = FS_BODY;
const SKILL_DESC_LINE_PX: f32 = LINE_H_BODY;
const RECHECK_H_PX: f32 = CONTROL_LARGE;

/// The status pill: 11px medium text in a bordered pill with a 6px dot.
fn status_pill(text: &str, tone: Color, base: Color) -> (El, f32) {
    let card = t().surface_raised;
    let fill = over(wash(base, 26), card);
    let border = over(wash(base, 102), card);
    let w = crate::view::widgets::badge_pill_width(text, FS_CAPTION, true, 8.0, true);
    let pill = crate::view::widgets::badge_pill(
        text,
        FS_CAPTION,
        true,
        tone,
        fill,
        Some((border, 1.0)),
        8.0,
        22.0,
        RADIUS_PILL,
        Some(base),
    );
    (pill, w)
}

/// The "Orchestration tools" block that opens the first card.
fn skill_row(state: &State, kp: &str, inner_w: f32) -> El {
    let title = tr("settings.orchestration_tools");
    let missing = state.orchestration_check().map(<[_]>::to_vec);
    let ready = missing.as_ref().is_some_and(Vec::is_empty);
    // Green when ready, amber when not: a mid tone for the dot, fill and border, a lighter (dark
    // theme) or darker (light theme) one for the text, so that it stays readable.
    let (pill_text, tone, base) = if ready {
        (
            tr("settings.orchestration_status_ready"),
            crate::view::brand::STATUS_READY_INK.get(),
            crate::view::brand::STATUS_READY,
        )
    } else {
        (
            tr("settings.orchestration_status_attention"),
            crate::view::brand::STATUS_ATTENTION_INK.get(),
            crate::view::brand::STATUS_ATTENTION,
        )
    };
    let error = missing.filter(|list| !list.is_empty()).map(|list| {
        let names: Vec<String> = list
            .iter()
            .map(|(role, program)| {
                let role = match role {
                    OrchestrationRole::Coordinator => "settings.orchestration_role_coordinator",
                    OrchestrationRole::Worker => "settings.orchestration_role_worker",
                    OrchestrationRole::Reviewer => "settings.orchestration_role_reviewer",
                };
                if program.is_empty() {
                    tr(role)
                } else {
                    format!("{program} ({})", tr(role))
                }
            })
            .collect();
        format!(
            "{} {}",
            tr("settings.orchestration_missing"),
            names.join(", ")
        )
    });
    let text_w = inner_w - SKILL_TILE_PX - SKILL_GAP_PX;
    let title_w = text_width_px_weight(
        &title,
        SKILL_TITLE_FS_PX,
        lumen_framework::FontWeight::SemiBold,
    ) + 1.0;
    let (pill, pill_w) = status_pill(&pill_text, tone, base);
    // The pill wraps under the title when the row is narrow.
    let wraps = title_w + 12.0 + pill_w > text_w;
    let title_row_h = if wraps {
        20.0 + 4.0 + PILL_H_PX
    } else {
        PILL_H_PX
    };
    let mut title_row = row()
        .size(Size::Fixed(text_w), Size::Fixed(title_row_h))
        .align(Align::Center)
        .gap(SPACE_LG);
    let title_el = El::text(title, SKILL_TITLE_FS_PX, fg_text())
        .semibold()
        .size(Size::Fixed(title_w.min(text_w)), Size::Fixed(CONTROL_INNER));
    if wraps {
        title_row = col()
            .size(Size::Fixed(text_w), Size::Fixed(title_row_h))
            .align(Align::Start)
            .gap(SPACE_XS)
            .child(title_el)
            .child(pill);
    } else {
        title_row = title_row.child(title_el).child(pill);
    }
    let mut text_col = col()
        .size(Size::Fixed(text_w), Size::Fixed(0.0))
        .gap(SPACE_XS)
        .child(title_row);
    let mut head_h = title_row_h;
    if let Some(error) = &error {
        let lines = wrap_to_width(error, FS_SMALL, text_w, false);
        let h = SKILL_ERROR_LINE_PX * lines.len().max(1) as f32;
        let mut err_col = col().size(Size::Fixed(text_w), Size::Fixed(h));
        for line in &lines {
            err_col = err_col.child(fixed_label(line, FS_SMALL, red(), SKILL_ERROR_LINE_PX));
        }
        text_col = text_col.child(err_col);
        head_h += 4.0 + h;
    }
    text_col = text_col.size(Size::Fixed(text_w), Size::Fixed(head_h));
    let head_h = head_h.max(SKILL_TILE_PX).ceil();
    let tile = row()
        .size(Size::Fixed(SKILL_TILE_PX), Size::Fixed(SKILL_TILE_PX))
        .radius(RADIUS_MD)
        .fill(t().surface)
        .border(over(t().border, t().surface), 1.0)
        .center()
        .child(El::icon(icons::svg(AppIcon::Workflow), ICON_XL, fg_text()));
    let header = row()
        .size(Size::Fixed(inner_w), Size::Fixed(head_h))
        .align(Align::Center)
        .gap(SKILL_GAP_PX)
        .child(tile)
        .child(text_col);
    let desc = tr("settings.orchestration_tools_desc");
    let desc_lines = wrap_to_width(&desc, SKILL_DESC_FS_PX, inner_w, false);
    // One pixel more than the line box alone gives.
    let desc_h = (SKILL_DESC_LINE_PX * desc_lines.len().max(1) as f32 + 1.0).ceil();
    let mut desc_col = col().size(Size::Fixed(inner_w), Size::Fixed(desc_h));
    for line in &desc_lines {
        desc_col = desc_col.child(fixed_label(
            line,
            SKILL_DESC_FS_PX,
            muted(),
            SKILL_DESC_LINE_PX,
        ));
    }
    let key = format!("{kp}settings.orch.recheck");
    let hovered = is_hovered(state, &key);
    let label = tr("settings.orchestration_recheck");
    let label_w = text_width_px_weight(&label, FS_EMPHASIS, lumen_framework::FontWeight::Medium) + 1.0;
    let button_w = 10.0 + 14.0 + 6.0 + label_w + 10.0;
    let recheck = crate::view::widgets::press::Pressable::new(key, label.clone())
        .rest(if hovered {
            select_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(button_w.ceil()), Size::Fixed(RECHECK_H_PX))
                .radius(RADIUS_SM)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .align(Align::Center)
                .gap(SPACE_SM)
                .child(El::icon(icons::svg(AppIcon::Refresh), ICON_MD, fg_text()))
                .child(
                    El::text(label, FS_EMPHASIS, fg_text())
                        .medium()
                        .size(Size::Fixed(label_w), Size::Fixed(LINE_H_BODY)),
                ),
            |s: &mut State| s.orchestration_recheck(),
        );
    let height = SKILL_PAD_Y_PX
        + SKILL_TOP_PX
        + head_h
        + 12.0
        + desc_h
        + 12.0
        + RECHECK_H_PX
        + SKILL_PAD_Y_PX;
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(Edges {
            left: 0.0,
            top: SKILL_PAD_Y_PX + SKILL_TOP_PX,
            right: 0.0,
            bottom: SKILL_PAD_Y_PX,
        })
        .gap(SPACE_LG)
        .child(header)
        .child(desc_col)
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(RECHECK_H_PX))
                .child(recheck),
        )
}

fn starter_icon(id: &str) -> AppIcon {
    match id {
        "handoff" | "worktree-handoff" => AppIcon::ArrowRightLeft,
        "child-sequence" => AppIcon::ListChecks,
        "child-parallel" => AppIcon::GitBranch,
        _ => AppIcon::Workflow,
    }
}

/// One starter button: a 32px icon tile and a title over a wrapping summary, 16px sides. Returns
/// the button and its height.
fn starter_card(
    state: &State,
    kp: &str,
    index: usize,
    width: f32,
    forced: Option<f32>,
) -> (El, f32) {
    let starter = &ORCHESTRATION_STARTERS[index];
    let title = tr(starter.title);
    let summary = tr(starter.summary);
    let text_w = (width - 2.0 - 32.0 - 32.0 - 12.0).max(80.0);
    let title_lines = wrap_to_width(&title, TITLE_FS_PX, text_w, true);
    let summary_lines = wrap_to_width(&summary, FS_SMALL, text_w, false);
    let title_h = TITLE_LINE_H_PX * title_lines.len().max(1) as f32;
    let summary_h = DESC_LINE_H_PX * summary_lines.len().max(1) as f32;
    let text_h = title_h + 4.0 + summary_h;
    let natural = 2.0 + 16.0 + text_h.max(34.0);
    let height = forced.map_or(natural, |h| h.max(natural));
    let key = format!("{kp}settings.orch.starter.{}", starter.id);
    let hovered = is_hovered(state, &key);
    let mut title_col = col().size(Size::Fixed(text_w), Size::Fixed(title_h));
    for line in &title_lines {
        title_col = title_col.child(fixed_label_medium(
            line,
            TITLE_FS_PX,
            fg_text(),
            TITLE_LINE_H_PX,
        ));
    }
    let mut summary_col = col().size(Size::Fixed(text_w), Size::Fixed(summary_h));
    for line in &summary_lines {
        summary_col = summary_col.child(fixed_label(line, FS_SMALL, muted(), DESC_LINE_H_PX));
    }
    let tile = row()
        .size(Size::Fixed(CONTROL_LARGE), Size::Fixed(CONTROL_LARGE))
        .radius(RADIUS_SM)
        .fill(t().surface)
        .border(over(t().border, t().surface), 1.0)
        .center()
        .child(El::icon(
            icons::svg(starter_icon(starter.id)),
            ICON_LG,
            muted(),
        ));
    let tile_col = col()
        .size(Size::Fixed(32.0), Size::Fixed(text_h.max(34.0)))
        .padding(Edges {
            left: 0.0,
            top: 2.0,
            right: 0.0,
            bottom: 0.0,
        })
        .child(tile);
    let card = crate::view::widgets::press::Pressable::new(key, title)
        .rest(if hovered {
            t().selected
        } else {
            control_fill()
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(height))
                .border(if hovered { t().ring } else { control_border() }, 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_XL + HAIRLINE, SPACE_MD))
                .gap(SPACE_LG)
                .child(tile_col)
                .child(
                    col()
                        .size(Size::Fixed(text_w), Size::Fixed(text_h))
                        .gap(SPACE_XS)
                        .child(title_col)
                        .child(summary_col),
                ),
            move |s: &mut State| s.orchestration_copy_starter(index),
        );
    (card, natural)
}

/// The "How to use it" grid: two columns from 520px, the odd last card spanning both.
fn starter_grid(state: &State, kp: &str, outer_w: f32) -> El {
    let two = outer_w >= 520.0;
    let count = ORCHESTRATION_STARTERS.len();
    let half = ((outer_w - 8.0) / 2.0).floor();
    // (first index, cards in the row, width of each card)
    let mut lines: Vec<(usize, usize, f32)> = Vec::new();
    let mut index = 0;
    while index < count {
        let spans = !two || (index == count - 1 && count % 2 == 1);
        let columns = if spans { 1 } else { 2 };
        lines.push((index, columns, if spans { outer_w } else { half }));
        index += columns;
    }
    let mut grid = col()
        .size(Size::Fixed(outer_w), Size::Fixed(0.0))
        .gap(SPACE_MD);
    let mut total = 8.0 * lines.len().saturating_sub(1) as f32;
    for (first, columns, width) in lines {
        // Cards of one row share the tallest height.
        let line_h = (first..first + columns)
            .map(|i| starter_card(state, kp, i, width, None).1)
            .fold(0.0_f32, f32::max);
        let mut line = row()
            .size(Size::Fixed(outer_w), Size::Fixed(line_h))
            .gap(SPACE_MD);
        for i in first..first + columns {
            line = line.child(starter_card(state, kp, i, width, Some(line_h)).0);
        }
        grid = grid.child(line);
        total += line_h;
    }
    grid.size(Size::Fixed(outer_w), Size::Fixed(total))
}

fn step_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    id: &str,
    title: &str,
    description: String,
    field: OrchestrationNumber,
) -> El {
    let step = |suffix: &str, sign: &str, icon: AppIcon, delta| {
        crate::view::settings::general::zoom_button(
            state,
            &format!("{kp}settings.orch.{id}.{suffix}"),
            format!("{} {sign}", tr(title)),
            icons::svg(icon),
            None,
            true,
            move |s: &mut State| {
                s.orchestration_step(field, delta);
            },
        )
    };
    settings_action_row(
        cols,
        tr(title).as_str(),
        description.as_str(),
        vec![
            step("down", "−", AppIcon::Minus, -1),
            step("up", "+", AppIcon::Plus, 1),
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

/// The skill, nesting and approval rows, and how to use the page.
fn page_rows(state: &State, cols: SettingsCols, kp: &str, config: &OrchestrationConfig) -> Vec<El> {
    let depth_field = text_field(
        state,
        kp,
        SettingsField::OrchestrationDepth,
        "settings.orchestration_depth",
        96.0,
    );
    vec![
        settings_group_marker(""),
        skill_row(state, kp, cols.content_w),
        anchored(
            state,
            kp,
            "orchestration-depth",
            settings_action_row(
                cols,
                tr("settings.orchestration_depth").as_str(),
                tr("settings.orchestration_depth_desc").as_str(),
                vec![
                    crate::view::settings::general::zoom_button(
                        state,
                        &format!("{kp}settings.orch.depth.down"),
                        format!("{} −", tr("settings.orchestration_depth")),
                        icons::svg(AppIcon::Minus),
                        None,
                        true,
                        |s: &mut State| {
                            s.orchestration_step(OrchestrationNumber::Depth, -1);
                            s.orchestration_sync_depth_field();
                        },
                    ),
                    depth_field,
                    crate::view::settings::general::zoom_button(
                        state,
                        &format!("{kp}settings.orch.depth.up"),
                        format!("{} +", tr("settings.orchestration_depth")),
                        icons::svg(AppIcon::Plus),
                        None,
                        true,
                        |s: &mut State| {
                            s.orchestration_step(OrchestrationNumber::Depth, 1);
                            s.orchestration_sync_depth_field();
                        },
                    ),
                ],
            ),
        ),
        settings_switch_row(
            state,
            cols,
            "settings.orchestration_auto_release",
            "settings.orchestration_auto_release_desc",
            config.worker_auto_release,
            &format!("{kp}settings.orch.release"),
            |s, on| s.orchestration_set_auto_release(on),
        ),
        settings_switch_row(
            state,
            cols,
            "settings.orchestration_approvals",
            "settings.orchestration_approvals_desc",
            config.coordinator_approvals,
            &format!("{kp}settings.orch.approvals"),
            |s, on| s.orchestration_set_coordinator_approvals(on),
        ),
        settings_bare_group_marker_desc(
            "settings.orchestration_howto",
            "settings.orchestration_howto_desc",
        ),
        starter_grid(state, kp, cols.content_w + 42.0),
    ]
}

/// How much runs at once, costs and how long.
fn runtime_rows(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    config: &OrchestrationConfig,
) -> Vec<El> {
    let concurrency = format!(
        "{} {}",
        tr("settings.orchestration_concurrency_desc"),
        config.max_concurrent
    );
    let max_agents = format!(
        "{} {}",
        tr("orchestration.settings.max_agents_desc"),
        config.max_agents
    );
    let budget = match config.budget_microusd {
        0 => tr("orchestration.settings.budget_off"),
        amount => format!(
            "{} {}",
            tr("orchestration.settings.budget_desc"),
            orchestration_usd(amount)
        ),
    };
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
    vec![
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
            "agents",
            "orchestration.settings.max_agents",
            max_agents,
            OrchestrationNumber::Agents,
        ),
        step_row(
            state,
            cols,
            kp,
            "budget",
            "orchestration.settings.budget",
            budget,
            OrchestrationNumber::Budget,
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
    ]
}

/// The program behind each role.
fn agent_rows(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    config: &OrchestrationConfig,
) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "settings.orchestration_agents",
        "settings.orchestration_agents_desc",
    )];
    for role in OrchestrationRole::ALL {
        let description = format!(
            "{} {}",
            tr("settings.orchestration_agent_current"),
            agent_summary(config.agent(role))
        );
        rows.push(agent_row(state, cols, kp, role, description));
    }
    rows
}

/// The default gates and the coordinator prompt.
fn gate_rows(state: &State, cols: SettingsCols, kp: &str, config: &OrchestrationConfig) -> Vec<El> {
    let runs = state.orchestration_runs();
    let mut rows = Vec::new();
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

pub(in crate::view) fn orchestration_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let config = state.orchestration_config();
    let mut rows = page_rows(state, cols, kp, &config);
    rows.extend(runtime_rows(state, cols, kp, &config));
    rows.extend(agent_rows(state, cols, kp, &config));
    rows.extend(gate_rows(state, cols, kp, &config));
    rows
}
