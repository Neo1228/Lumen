//! Session history page: search across every session, filter by workspace, model, date and
//! errors, then open, fork, export, delete or act on a selection.

use crate::state::i18n::Arg;
use crate::state::{HistoryRow, State};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::pill_button;
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_tokens, short_time_ago};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, accent, cyan, dim, divider, fg_text, muted, red,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, hairline, spacer,
};

const SEARCH_H: f32 = 34.0;
const FILTER_H: f32 = 34.0;
const BULK_H: f32 = 34.0;
const ROW_H: f32 = 68.0;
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

    blocks.push(search_row(state, width));
    total += SEARCH_H + GAP;
    blocks.push(filter_row(state, width));
    total += FILTER_H + GAP;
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
            total += ROW_H + GAP;
        }
    }
    total += 8.0;
    let body = col()
        .key("history.body")
        .size(Size::Fixed(width), Size::Fixed(total))
        .gap(GAP)
        .children(blocks);
    (body, total)
}

fn search_row(state: &State, width: f32) -> El {
    let query = state.history_query().to_owned();
    let placeholder = tr("history.search_placeholder");
    let shown = if query.is_empty() {
        placeholder.to_owned()
    } else {
        query.clone()
    };
    let text_color = if query.is_empty() { dim() } else { fg_text() };
    let mut el = row()
        .key("history.search")
        .role("text")
        .label(placeholder.clone())
        .size(Size::Fixed(width), Size::Fixed(SEARCH_H))
        .fill(t().input)
        .border(t().ring, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .on_press(|_s: &mut State| {})
        .child(line("⌕", FS_BODY, muted(), 18.0))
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

fn filter_row(state: &State, width: f32) -> El {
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
    row()
        .key("history.filters")
        .size(Size::Fixed(width), Size::Fixed(FILTER_H))
        .align(Align::Center)
        .gap(6.0)
        .child(
            pill_button(
                state,
                &ws_label,
                "history.filter.workspace",
                150.0,
                state.history_workspace_filter().is_some(),
            )
            .on_press(|s: &mut State| s.history_cycle_workspace()),
        )
        .child(
            pill_button(
                state,
                &model_label,
                "history.filter.model",
                140.0,
                state.history_model_filter().is_some(),
            )
            .on_press(|s: &mut State| s.history_cycle_model()),
        )
        .child(
            pill_button(
                state,
                &tr_args("history.date_filter", &[("range", Arg::Str(range))]),
                "history.filter.range",
                108.0,
                range != "All",
            )
            .on_press(|s: &mut State| s.history_cycle_range()),
        )
        .child({
            let errors_label = if errors {
                tr("history.errors_only")
            } else {
                tr("history.has_errors")
            };
            pill_button(state, &errors_label, "history.filter.errors", 100.0, errors)
                .on_press(|s: &mut State| s.history_toggle_errors())
        })
        .child(spacer())
        .child(
            pill_button(
                state,
                &tr("history.reset"),
                "history.filter.reset",
                64.0,
                false,
            )
            .on_press(|s: &mut State| s.history_clear_filters()),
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
        .border(t().panel_border, 1.0)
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
    let actions_w = 236.0;
    let text_w = (width - actions_w - 44.0).max(100.0);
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
            cyan(),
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
    let checkbox = pill_button(
        state,
        if item.selected { "✓" } else { "" },
        &format!("history.select.{id}"),
        26.0,
        item.selected,
    )
    .label(select_label)
    .on_press(move |s: &mut State| s.history_toggle_select(&toggle_id));
    row()
        .key(format!("history.row.{index}"))
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .fill(if item.selected {
            t().accent
        } else {
            t().panel_surface
        })
        .border(t().panel_border, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .align(Align::Center)
        .gap(8.0)
        .child(checkbox)
        .child(content)
        .child(
            row()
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
                        52.0,
                        false,
                    )
                    .on_press(move |s: &mut State| s.history_delete(&delete_id)),
                ),
        )
}
