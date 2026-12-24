//! Session history page: search across every session, filter by workspace, model, date and
//! errors, then open, fork, export, delete or act on a selection.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{HistoryRow, State};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{pill_button, pill_button_capped, pill_width};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_tokens, short_time_ago};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, accent, dim, divider, fg_text, muted, red,
};
use crate::view::theme::{ICON_MD, ICON_SM, RADIUS_SM, RADIUS_XS};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered, spacer,
};

const SEARCH_H: f32 = 34.0;
const FILTER_H: f32 = 34.0;
const BULK_H: f32 = 34.0;
const ROW_H: f32 = 68.0;
/// Height of a row whose actions sit under the text (a narrow page).
const ROW_H_STACKED: f32 = 104.0;
/// Least width the text column needs beside the action pills.
const ROW_TEXT_MIN: f32 = 160.0;

/// Pill widths of the four row actions.
fn row_action_widths() -> [f32; 4] {
    [
        pill_width(&tr("history.open"), 48.0),
        pill_width(&tr("history.fork"), 44.0),
        pill_width(&tr("history.export"), 54.0),
        pill_width(&tr("history.delete"), 56.0),
    ]
}

/// Whether the row actions drop under the text at this row width.
fn row_stacked(width: f32) -> bool {
    let actions_w = row_action_widths().iter().sum::<f32>() + 4.0 * 3.0;
    width - actions_w - 44.0 < ROW_TEXT_MIN
}
const GAP: f32 = 8.0;

fn line(text: impl Into<String>, size: f32, color: Color, h: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(h))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(super) fn history_body(state: &State, width: f32) -> (El, f32) {
    let rows = state.history_rows();
    let selected = state.history_selected_count();
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;

    blocks.push(crate::view::history_cli::mode_row(state, width));
    total += crate::view::history_cli::MODE_ROW_H + GAP;
    blocks.push(search_row(state, width));
    total += SEARCH_H + GAP;
    if state.history_cli_mode() {
        let (mut cli, cli_h) = crate::view::history_cli::cli_blocks(state, width);
        blocks.append(&mut cli);
        total += cli_h + 8.0;
        let body = col()
            .key("history.body")
            .role("list")
            .label(tr("chat_agents.history_cli.list_label"))
            .size(Size::Fixed(width), Size::Fixed(total))
            .gap(GAP)
            .children(blocks);
        return (body, total);
    }
    let (filters, filters_h) = filter_row(state, width);
    blocks.push(filters);
    total += filters_h + GAP;
    if selected > 0 {
        blocks.push(bulk_row(state, width, &rows, selected));
        total += BULK_H + GAP;
    }
    let action = state.history_last_action().to_owned();
    if !action.is_empty() {
        blocks.push(
            row()
                .key("history.action")
                .size(Size::Fixed(width), Size::Fixed(18.0))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&action, FS_TINY, width - 8.0, false),
                    FS_TINY,
                    dim(),
                    16.0,
                )),
        );
        total += 18.0 + GAP;
    }
    blocks.push(hairline(divider(), 1.0));
    total += 1.0 + GAP;

    if rows.is_empty() {
        let h = 120.0;
        blocks.push(
            col()
                .key("history.empty")
                .size(Size::Fixed(width), Size::Fixed(h))
                .center()
                .gap(6.0)
                .child(fixed_label_semibold(
                    &tr("history.empty_title"),
                    FS_BODY,
                    fg_text(),
                    20.0,
                ))
                .child(fixed_label(
                    &tr("history.empty_hint"),
                    FS_SMALL,
                    muted(),
                    18.0,
                )),
        );
        total += h;
    } else {
        let now = now_secs();
        for (index, row) in rows.iter().enumerate() {
            blocks.push(history_row(state, width, index, row, now));
            total += if row_stacked(width) {
                ROW_H_STACKED
            } else {
                ROW_H
            } + GAP;
        }
    }
    total += 8.0;
    let body = col()
        .key("history.body")
        .role("list")
        .label(tr("history.list_label"))
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(GAP)
        .children(blocks);
    (body, total)
}

fn search_row(state: &State, width: f32) -> El {
    let query = state.history_query().to_owned();
    let placeholder = if state.history_cli_mode() {
        tr("chat_agents.history_cli.search_placeholder")
    } else {
        tr("history.search_placeholder")
    };
    let shown = if query.is_empty() {
        placeholder.to_owned()
    } else {
        query.clone()
    };
    let text_color = if query.is_empty() { dim() } else { fg_text() };
    let mut el = row()
        .key("history.search")
        .role("textbox")
        .focusable(true)
        .label(placeholder.clone())
        .size(Size::Fixed(width), Size::Fixed(SEARCH_H))
        .fill(crate::view::settings::fields::control_fill())
        .border(crate::view::theme::control_border(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(|_s: &mut State| {})
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
        .child(line(
            fit_text(&shown, FS_BODY, (width - 110.0).max(60.0), false),
            FS_BODY,
            text_color,
            18.0,
        ))
        .child(spacer());
    if !query.is_empty() {
        el = el.child(
            pill_button(
                state,
                &tr("history.clear"),
                "history.search.clear",
                56.0,
                false,
            )
            .on_press(|s: &mut State| s.history_clear_query()),
        );
    }
    el
}

/// Narrowest a flexible filter pill shrinks to before the row wraps.
const FILTER_PILL_FLOOR: f32 = 72.0;
const FILTER_GAP: f32 = 6.0;

struct FilterPill {
    label: String,
    key: &'static str,
    min: f32,
    active: bool,
    press: fn(&mut State),
    /// The reset pill keeps its natural width; the others yield space.
    flexible: bool,
}

/// Shrink the flexible pills (widest first) until the pills and their gaps fit `width`.
fn fit_filter_widths(pills: &[&FilterPill], width: f32) -> Vec<f32> {
    let mut widths: Vec<f32> = pills
        .iter()
        .map(|pill| pill_width(&pill.label, pill.min))
        .collect();
    let gaps = FILTER_GAP * pills.len().saturating_sub(1) as f32;
    let mut excess = widths.iter().sum::<f32>() + gaps - width;
    while excess > 0.0 {
        let widest = pills
            .iter()
            .enumerate()
            .filter(|(index, pill)| pill.flexible && widths[*index] > FILTER_PILL_FLOOR)
            .max_by(|a, b| widths[a.0].total_cmp(&widths[b.0]))
            .map(|(index, _)| index);
        let Some(index) = widest else {
            break;
        };
        let cut = excess.min(widths[index] - FILTER_PILL_FLOOR).ceil();
        widths[index] -= cut;
        excess -= cut;
    }
    widths
}

fn filter_line(state: &State, pills: &[&FilterPill], width: f32) -> El {
    let widths = fit_filter_widths(pills, width);
    let mut line = row()
        .size(Size::Fixed(width), Size::Fixed(FILTER_H))
        .align(Align::Center)
        .gap(FILTER_GAP);
    for (pill, pill_w) in pills.iter().zip(widths) {
        if pill.key == "history.filter.reset" {
            line = line.child(spacer());
        }
        line = line.child(
            pill_button_capped(state, &pill.label, pill.key, pill.min, pill_w, pill.active)
                .on_press(pill.press),
        );
    }
    line
}

/// The filter pills as one row, or two rows when even the shrunk pills do not fit `width`.
/// Returns the element and its height.
fn filter_row(state: &State, width: f32) -> (El, f32) {
    let workspace = state
        .history_workspace_filter()
        .map_or_else(|| tr("history.all_workspaces"), short_workspace);
    let model = state
        .history_model_filter()
        .map_or_else(|| tr("history.all_models"), str::to_owned);
    let range = state.history_range().short_label();
    let errors = state.history_errors_only();
    let compact = width < 640.0;
    let ws_label = if compact {
        tr_args(
            "history.ws_filter",
            &[(
                "name",
                Arg::Str(&fit_text(&workspace, FS_SMALL, 80.0, false)),
            )],
        )
    } else {
        workspace.clone()
    };
    let model_label = if compact {
        tr_args(
            "history.model_filter",
            &[("name", Arg::Str(&fit_text(&model, FS_SMALL, 80.0, false)))],
        )
    } else {
        model.clone()
    };
    let pills = [
        FilterPill {
            label: ws_label,
            key: "history.filter.workspace",
            min: 150.0,
            active: state.history_workspace_filter().is_some(),
            press: |s| {
                s.history_cycle_workspace();
            },
            flexible: true,
        },
        FilterPill {
            label: model_label,
            key: "history.filter.model",
            min: 140.0,
            active: state.history_model_filter().is_some(),
            press: |s| {
                s.history_cycle_model();
            },
            flexible: true,
        },
        FilterPill {
            label: tr_args(
                "history.date_filter",
                &[("range", Arg::Str(&crate::state::i18n::tr_source(range)))],
            ),
            key: "history.filter.range",
            min: 108.0,
            active: range != "All",
            press: |s| {
                s.history_cycle_range();
            },
            flexible: true,
        },
        FilterPill {
            label: if errors {
                tr("history.errors_only")
            } else {
                tr("history.has_errors")
            },
            key: "history.filter.errors",
            min: 100.0,
            active: errors,
            press: |s| {
                s.history_toggle_errors();
            },
            flexible: true,
        },
        FilterPill {
            label: tr("history.reset"),
            key: "history.filter.reset",
            min: 64.0,
            active: false,
            press: |s| {
                s.history_clear_filters();
            },
            flexible: false,
        },
    ];
    let all: Vec<&FilterPill> = pills.iter().collect();
    let widths = fit_filter_widths(&all, width);
    let needed = widths.iter().sum::<f32>() + FILTER_GAP * (all.len() - 1) as f32;
    if needed <= width {
        return (
            filter_line(state, &all, width)
                .key("history.filters")
                .size(Size::Fixed(width), Size::Fixed(FILTER_H)),
            FILTER_H,
        );
    }
    let height = FILTER_H * 2.0 + GAP;
    let (first, second) = all.split_at(2);
    (
        col()
            .key("history.filters")
            .size(Size::Fixed(width), Size::Fixed(height))
            .gap(GAP)
            .child(filter_line(state, first, width))
            .child(filter_line(state, second, width)),
        height,
    )
}

fn short_workspace(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn bulk_row(state: &State, width: f32, rows: &[HistoryRow], selected: usize) -> El {
    let armed = state.history_delete_selected_armed_state();
    let all_selected = !rows.is_empty() && rows.iter().all(|row| row.selected);
    row()
        .key("history.bulk")
        .size(Size::Fixed(width), Size::Fixed(BULK_H))
        .fill(t().panel_surface)
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 0.0))
        .align(Align::Center)
        .gap(6.0)
        .child(fixed_label_medium(
            &tr_args("history.selected_n", &[("n", Arg::Usize(selected))]),
            FS_SMALL,
            fg_text(),
            17.0,
        ))
        .child({
            let all_label = if all_selected {
                tr("history.clear")
            } else {
                tr("history.select_all")
            };
            pill_button(state, &all_label, "history.bulk.all", 84.0, false).on_press(
                move |s: &mut State| {
                    if all_selected {
                        s.history_clear_selection();
                    } else {
                        s.history_select_all();
                    }
                },
            )
        })
        .child(spacer())
        .child(
            pill_button(
                state,
                &tr("history.export_selected"),
                "history.bulk.export",
                116.0,
                false,
            )
            .on_press(|s: &mut State| {
                s.history_export_selected();
            }),
        )
        .child({
            let delete_label = if armed {
                tr("history.press_again")
            } else {
                tr("history.delete_selected")
            };
            pill_button(state, &delete_label, "history.bulk.delete", 116.0, armed).on_press(
                |s: &mut State| {
                    s.history_delete_selected_armed();
                },
            )
        })
}

/// The row's selection box: a 16px mark inside a 24px checkbox target.
fn select_box(
    selected: bool,
    hovered: bool,
    id: &str,
    label: String,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let edge = if selected {
        t().accent_foreground
    } else if hovered {
        fg_text()
    } else {
        muted()
    };
    let mark = row()
        .size(Size::Fixed(16.0), Size::Fixed(16.0))
        .fill(if selected {
            t().accent_foreground
        } else {
            Color::TRANSPARENT
        })
        .border(edge, 1.0)
        .radius(RADIUS_XS)
        .center()
        .child(if selected {
            El::icon(icons::svg(AppIcon::Check), ICON_SM, t().accent)
        } else {
            row().size(Size::Fixed(0.0), Size::Fixed(0.0))
        });
    crate::view::widgets::press::Pressable::new(format!("history.select.{id}"), label)
        .build(
            row()
                .size(Size::Fixed(24.0), Size::Fixed(24.0))
                .radius(RADIUS_SM)
                .center()
                .child(mark),
            press,
        )
        .role("checkbox")
        .checked(selected)
}

fn history_row(state: &State, width: f32, index: usize, item: &HistoryRow, now: u64) -> El {
    let id = item.session_id.clone();
    let toggle_id = id.clone();
    let fork_id = id.clone();
    let export_id = id.clone();
    let delete_id = id.clone();
    let title = if item.title.trim().is_empty() {
        tr("history.untitled")
    } else {
        item.title.clone()
    };
    let age = short_time_ago(item.updated, now);
    let empty_session = tr("history.empty_session");
    let meta = tr_args(
        "history.row_meta",
        &[
            ("workspace", Arg::Str(&short_workspace(&item.workspace))),
            ("model", Arg::Str(&item.model)),
            ("age", Arg::Str(&age)),
            ("messages", Arg::Usize(item.messages)),
            ("tokens", Arg::Str(&format_tokens(item.tokens))),
            ("cost", Arg::Str(&format!("{:.2}", item.cost))),
        ],
    );
    let actions_w = row_action_widths().iter().sum::<f32>() + 4.0 * 3.0;
    let stacked = row_stacked(width);
    let text_w = if stacked {
        width - 52.0
    } else {
        width - actions_w - 52.0
    };
    let mut content = col()
        .size(Size::Grow(1.0), Size::Fixed(52.0))
        .justify(Justify::Center)
        .gap(2.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .align(Align::Center)
                .gap(6.0)
                .child(fixed_label_medium(
                    &fit_text(&title, FS_BODY, text_w - 60.0, false),
                    FS_BODY,
                    fg_text(),
                    19.0,
                ))
                .then_if(item.errors > 0, |el| {
                    el.child(fixed_label(
                        &tr_args("history.error_count", &[("n", Arg::Usize(item.errors))]),
                        FS_TINY,
                        red(),
                        15.0,
                    ))
                }),
        )
        .child(line(
            fit_text(
                if item.preview.is_empty() {
                    empty_session.as_str()
                } else {
                    item.preview.as_str()
                },
                FS_SMALL,
                text_w,
                false,
            ),
            FS_SMALL,
            muted(),
            17.0,
        ))
        .child(line(
            fit_text(&meta, FS_TINY, text_w, false),
            FS_TINY,
            muted(),
            15.0,
        ));
    if item.selected {
        content = content.child(
            row()
                .size(Size::Fixed(2.0), Size::Fixed(52.0))
                .fill(accent())
                .absolute(0.0, 0.0),
        );
    }
    let select_label = tr_args(
        "history.select_aria",
        &[
            (
                "action",
                Arg::Str(&if item.selected {
                    tr("history.deselect")
                } else {
                    tr("history.select")
                }),
            ),
            ("title", Arg::Str(&item.title)),
        ],
    );
    let hovered = is_hovered(state, &format!("history.select.{id}"));
    let checkbox = select_box(item.selected, hovered, &id, select_label, move |s| {
        s.history_toggle_select(&toggle_id);
    });
    let actions = row()
        .size(Size::Fixed(actions_w), Size::Fixed(28.0))
        .align(Align::Center)
        .gap(4.0)
        .justify(Justify::End)
        .child(
            pill_button(
                state,
                &tr("history.open"),
                &format!("history.open.{id}"),
                48.0,
                false,
            )
            .on_press(move |s: &mut State| {
                s.history_open(&id);
            }),
        )
        .child(
            pill_button(
                state,
                &tr("history.fork"),
                &format!("history.fork.{fork_id}"),
                44.0,
                false,
            )
            .on_press(move |s: &mut State| {
                s.history_fork(&fork_id);
            }),
        )
        .child(
            pill_button(
                state,
                &tr("history.export"),
                &format!("history.export.{export_id}"),
                54.0,
                false,
            )
            .on_press(move |s: &mut State| {
                s.history_export(&export_id);
            }),
        )
        .child(
            pill_button(
                state,
                &tr("history.delete"),
                &format!("history.delete.{delete_id}"),
                56.0,
                false,
            )
            .on_press(move |s: &mut State| s.history_delete(&delete_id)),
        );
    let shell = if stacked {
        col()
            .key(format!("history.row.{index}"))
            .size(Size::Fixed(width), Size::Fixed(ROW_H_STACKED))
            .padding(Edges::xy(8.0, 8.0))
            .gap(8.0)
            .child(
                row()
                    .size(Size::Fixed(width - 16.0), Size::Fixed(52.0))
                    .align(Align::Center)
                    .gap(8.0)
                    .child(checkbox)
                    .child(content),
            )
            .child(
                row()
                    .size(Size::Fixed(width - 16.0), Size::Fixed(28.0))
                    .justify(Justify::End)
                    .child(actions),
            )
    } else {
        row()
            .key(format!("history.row.{index}"))
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .padding(Edges::xy(8.0, 0.0))
            .align(Align::Center)
            .gap(8.0)
            .child(checkbox)
            .child(content)
            .child(actions)
    };
    shell
        .fill(if item.selected {
            t().accent
        } else {
            t().panel_surface
        })
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
}
