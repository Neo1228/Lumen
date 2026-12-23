//! Tasks pane: task providers, what appears in Tasks, and pull request defaults.

use crate::state::IntegrationChip;
use crate::view::theme::{FS_LABEL, FS_MD, FS_SMALL, ICON_LG, RADIUS_MD, RADIUS_PILL};
use lumen_integrations::accounts::Provider;
use lumen_integrations::forge::MergeMethod;

use crate::icons::{self, AppIcon};
use crate::state::{TaskKindFilter, TaskSourceFilter, TaskStateFilter};
use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_group_marker_desc, settings_info_row, settings_select_row,
    settings_toggle_row,
};
use crate::view::theme::{dim, fg_text, muted, over, wash, yellow};

const METHODS: [(MergeMethod, &str, &str); 3] = [
    (MergeMethod::Merge, "Merge commit", "merge"),
    (MergeMethod::Squash, "Squash", "squash"),
    (MergeMethod::Rebase, "Rebase", "rebase"),
];

fn pill(text: &str) -> El {
    crate::view::widgets::badge_pill(
        text,
        12.0,
        true,
        yellow(),
        wash(yellow(), 24),
        Some((over(yellow(), t().card), 1.0)),
        12.0,
        20.0,
        999.0,
        None,
    )
}

fn count_chip(text: &str) -> El {
    crate::view::widgets::badge_pill(
        text,
        12.0,
        false,
        muted(),
        over(t().accent, t().card),
        None,
        9.0,
        20.0,
        999.0,
        None,
    )
}

fn provider_icon(icon: &'static str) -> El {
    row()
        .size(Size::Fixed(32.0), Size::Fixed(32.0))
        .radius(RADIUS_MD)
        .fill(over(wash(t().accent, 102), t().card))
        .border(over(t().border, t().card), 1.0)
        .center()
        .child(El::icon(icon, ICON_LG, fg_text()))
}

#[allow(clippy::too_many_arguments)]
fn provider_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    id: &str,
    icon: &'static str,
    name: &str,
    desc: &str,
    status: &str,
    count: &str,
    shown: bool,
    expanded: bool,
) -> El {
    let content_w = cols.content_w;
    let show_label = tr(if shown { "Hide" } else { "Show" });
    let btn_w = 62.0;
    let text_w = (content_w - 40.0 - 32.0 - 14.0 - btn_w - 8.0 - 20.0 - 16.0).max(48.0);
    let compact_provider = text_w < 240.0;
    let desc_lines =
        crate::view::text::wrap_to_width(&tr(desc), 12.5, (text_w - 12.0).max(24.0), false);
    let desc_h = 17.0 * desc_lines.len().max(1) as f32;
    let col_h = (20.0 + 2.0 + desc_h).max(42.0);
    // The reference provider card is `py-3.5` around its wrapped label and description.
    let row_h = 70.0_f32.max(col_h + 28.0);
    let toggle_id = id.to_owned();
    let mut desc_col = col().size(Size::Fixed(text_w), Size::Fixed(desc_h));
    for line in &desc_lines {
        desc_col = desc_col.child(
            El::text(
                crate::view::text::fit_text(line, 12.5, text_w, false),
                FS_LABEL,
                muted(),
            )
            .size(Size::Fixed(text_w), Size::Fixed(17.0)),
        );
    }
    let mut left = row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .align(Align::Center)
        .gap(14.0)
        .child(provider_icon(icon))
        .child(
            col()
                .size(Size::Fixed(text_w), Size::Fixed(col_h))
                .justify(Justify::Center)
                .gap(2.0)
                .child({
                    let mut title_row = row()
                        .size(Size::Fixed(text_w), Size::Fixed(20.0))
                        .align(Align::Center)
                        .gap(8.0)
                        .child(
                            El::text(
                                crate::view::text::fit_text(
                                    &tr(name),
                                    14.0,
                                    if compact_provider {
                                        (text_w - 48.0).max(24.0)
                                    } else {
                                        (text_w - 170.0).max(24.0)
                                    },
                                    true,
                                ),
                                FS_MD,
                                fg_text(),
                            )
                            .medium(),
                        );
                    if !compact_provider {
                        title_row = title_row.child(pill(&tr(status)));
                    }
                    title_row.child(count_chip(count))
                })
                .child(desc_col),
        );
    if text_w < 80.0 {
        left = left.size(Size::Grow(1.0), Size::Fixed(row_h));
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .align(Align::Center)
        .gap(8.0)
        .padding(Edges::xy(20.0, 0.0))
        .child(left)
        .child(
            action_button(
                state,
                kp,
                &format!("tasks.provider.{id}.toggle"),
                &show_label,
                move |s| {
                    let now = match toggle_id.as_str() {
                        "github" => !s.pane_prefs().task_show_github,
                        "gitlab" => !s.pane_prefs().task_show_gitlab,
                        "linear" => !s.pane_prefs().task_show_linear,
                        _ => !s.pane_prefs().task_show_jira,
                    };
                    s.set_task_provider_shown(&toggle_id, now);
                },
            )
            .label(crate::view::i18n::tr_args(
                if shown {
                    "korean.browser.hide"
                } else {
                    "korean.menu.show"
                },
                &[(
                    if shown { "provider" } else { "name" },
                    crate::state::i18n::Arg::Str(name),
                )],
            )),
        )
        .child(crate::view::widgets::disclosure_chevron(
            format!("{kp}tasks.provider.chev.{id}"),
            expanded,
            16.0,
            dim(),
        ))
}

fn step_row(cols: SettingsCols, number: &str, title: &str, desc: &str, button: El) -> El {
    let text_w = (cols.content_w - 40.0 - 32.0 - 14.0 - 160.0).max(48.0);
    let title_w = text_w.max(48.0);
    let title_lines =
        crate::view::text::wrap_to_width(&tr(title), 14.0, (title_w - 8.0).max(24.0), true);
    let desc_lines =
        crate::view::text::wrap_to_width(&tr(desc), 12.5, (title_w - 16.0).max(24.0), false);
    let title_h = 20.0 * title_lines.len().max(1) as f32;
    let desc_h = 17.0 * desc_lines.len().max(1) as f32;
    let text_h = title_h + 2.0 + desc_h;
    let row_h = 56.0_f32.max(text_h + 17.0);
    let mut title_col = col().size(Size::Fixed(title_w), Size::Fixed(title_h));
    for line in &title_lines {
        let shown = crate::view::text::fit_text(line, 14.0, title_w, true);
        title_col = title_col.child(El::text(shown, FS_MD, fg_text()).medium().size(
            Size::Fixed(
                crate::view::text::text_width_px_weight(
                    line,
                    14.0,
                    lumen_framework::FontWeight::Medium,
                ) + 1.0,
            ),
            Size::Fixed(20.0),
        ));
    }
    let mut desc_col = col().size(Size::Fixed(title_w), Size::Fixed(desc_h));
    for line in &desc_lines {
        desc_col = desc_col.child(
            El::text(
                crate::view::text::fit_text(line, 12.5, title_w, false),
                FS_LABEL,
                muted(),
            )
            .size(Size::Fixed(title_w), Size::Fixed(17.0)),
        );
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .align(Align::Center)
        .gap(14.0)
        .padding(Edges::xy(44.0, 0.0))
        .child(
            row()
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .radius(RADIUS_PILL)
                .fill(over(t().accent, t().card))
                .center()
                .child(El::text(number.to_owned(), FS_SMALL, muted())),
        )
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(text_h))
                .justify(Justify::Center)
                .gap(2.0)
                .child(title_col)
                .child(desc_col),
        )
        .child(button)
}

pub(super) fn tasks_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let prefs = state.settings_ui().workflow();
    let p = state.pane_prefs();
    let (source, kind, task_state, method) = (
        prefs.task_source(),
        prefs.task_kind(),
        prefs.task_state(),
        prefs.merge_method(),
    );
    let source_keys: Vec<String> = TaskSourceFilter::ALL
        .iter()
        .enumerate()
        .map(|(index, _)| format!("settings.tasks.source.{index}"))
        .collect();
    let source_options: Vec<(&str, &str, bool, TaskSourceFilter)> = TaskSourceFilter::ALL
        .iter()
        .enumerate()
        .filter(|(_, choice)| match choice {
            TaskSourceFilter::All => true,
            TaskSourceFilter::GitHub => p.task_show_github,
            TaskSourceFilter::GitLab => p.task_show_gitlab,
            TaskSourceFilter::Linear => p.task_show_linear,
            TaskSourceFilter::Jira => p.task_show_jira,
        })
        .map(|(index, choice)| {
            (
                choice.label(),
                source_keys[index].as_str(),
                source == *choice,
                *choice,
            )
        })
        .collect();
    let kind_keys: Vec<String> = TaskKindFilter::ALL
        .iter()
        .enumerate()
        .map(|(index, _)| format!("settings.tasks.kind.{index}"))
        .collect();
    let kind_options: Vec<(&str, &str, bool, TaskKindFilter)> = TaskKindFilter::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice.label(),
                kind_keys[index].as_str(),
                kind == *choice,
                *choice,
            )
        })
        .collect();
    let states = [TaskStateFilter::Open, TaskStateFilter::All];
    let state_keys = ["settings.tasks.state.open", "settings.tasks.state.all"];
    let state_options: Vec<(&str, &str, bool, TaskStateFilter)> = states
        .iter()
        .zip(state_keys)
        .map(|(choice, key)| (choice.label(), key, task_state == *choice, *choice))
        .collect();
    let method_keys: Vec<String> = METHODS
        .iter()
        .map(|(_, _, id)| format!("settings.tasks.merge.{id}"))
        .collect();
    let method_options: Vec<(&str, &str, bool, MergeMethod)> = METHODS
        .iter()
        .enumerate()
        .map(|(index, (choice, label, _))| {
            (
                *label,
                method_keys[index].as_str(),
                method == *choice,
                *choice,
            )
        })
        .collect();
    let mut rows = vec![settings_group_marker_desc(
        "Task management setup",
        "Connect providers and keep at least one visible in Tasks. Install the Linear skill for agents to read and update tickets.",
    )];
    let needs_setup = [
        (Provider::GitHub, p.task_show_github),
        (Provider::GitLab, p.task_show_gitlab),
        (Provider::Linear, p.task_show_linear),
        (Provider::Jira, p.task_show_jira),
    ]
    .into_iter()
    .any(|(provider, shown)| {
        shown && state.integrations().chip(provider) != IntegrationChip::Connected
    });
    if needs_setup {
        rows.push(settings_info_row(
            "settings_a.tasks.setup_banner",
            tr("settings_a.tasks.setup_banner_desc"),
        ));
    }
    rows.push(provider_row(
        state,
        cols,
        kp,
        "github",
        icons::svg(AppIcon::Globe),
        "GitHub",
        "Browse GitHub issues and start workspaces from them.",
        "Connect required",
        "1/2",
        p.task_show_github,
        true,
    ));
    rows.push(step_row(
        cols,
        "1",
        "Connect GitHub",
        "Install and authenticate the CLI under Tasks so Lumen can load issues.",
        action_button(state, kp, "tasks.open", "Open Tasks", |s| s.open_tasks()),
    ));
    let gh_key = "github".to_owned();
    rows.push(step_row(
        cols,
        "2",
        "Show in tasks",
        "Include this provider in the Tasks source picker and sidebar shortcuts.",
        action_button(state, kp, "tasks.provider.github.show2", "Hide", move |s| {
            let now = !s.pane_prefs().task_show_github;
            s.set_task_provider_shown(&gh_key, now);
        }),
    ));
    for (id, icon, name, desc, count) in [
        (
            "gitlab",
            icons::svg(AppIcon::ListChecks),
            "GitLab",
            "Browse GitLab issues and start workspaces from them.",
            "1/2",
        ),
        (
            "linear",
            icons::svg(AppIcon::Brain),
            "Linear",
            "Connect Linear, install the agent skill, and show it in Tasks.",
            "1/3",
        ),
        (
            "jira",
            icons::svg(AppIcon::Server),
            "Jira",
            "Connect Jira Cloud or self-hosted Jira and show it in Tasks.",
            "1/2",
        ),
    ] {
        let shown = match id {
            "gitlab" => p.task_show_gitlab,
            "linear" => p.task_show_linear,
            _ => p.task_show_jira,
        };
        rows.push(provider_row(
            state,
            cols,
            kp,
            id,
            icon,
            name,
            desc,
            "Connect required",
            count,
            shown,
            false,
        ));
    }
    rows.push(crate::view::settings::rows::settings_action_row(
        cols,
        "settings_a.tasks.provider_hint",
        "",
        vec![action_button(
            state,
            kp,
            "tasks.open.integrations",
            "settings_a.tasks.open_integrations",
            |s| s.show_settings_pane(crate::state::SettingsPane::Integrations),
        )],
    ));
    rows.extend([
        settings_group_marker_desc(
            "Task sources",
            "Defaults for the source, type and state the Tasks page shows.",
        ),
        anchored(
            state,
            kp,
            "tasks-source",
            settings_select_row(
                state,
                small,
                "Default task source",
                "Where the Tasks page loads items from when it first opens.",
                &source_options,
                "tasks_source",
                kp,
                State::settings_set_tasks_source,
            ),
        ),
        anchored(
            state,
            kp,
            "tasks-kind",
            settings_toggle_row(
                state,
                small,
                "Default task type",
                "Issues, pull requests or both.",
                &kind_options,
                kp,
                State::settings_set_tasks_kind,
            ),
        ),
        anchored(
            state,
            kp,
            "tasks-state",
            settings_toggle_row(
                state,
                small,
                "Default task state",
                "Open items only, or every state.",
                &state_options,
                kp,
                State::settings_set_tasks_state,
            ),
        ),
        settings_group_marker_desc(
            "Pull requests",
            "Default merge method for pull requests opened in Tasks.",
        ),
        anchored(
            state,
            kp,
            "merge-method",
            settings_toggle_row(
                state,
                small,
                "Merge method",
                "Strategy a pull request page starts on; the page can still change it.",
                &method_options,
                kp,
                State::settings_set_merge_method,
            ),
        ),
    ]);
    rows
}
