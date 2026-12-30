//! Session history page: search across every session, filter by workspace, model, date and
//! errors, then open, fork, export, delete or act on a selection.

use crate::icons::{self, AppIcon};
use crate::state::{HistoryRow, State};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{pill_button, pill_button_capped, pill_width};
use crate::view::prelude::*;
use crate::view::settings::select;
use crate::view::text::{fit_text, format_tokens, short_time_ago, text_width_px_weight};
use crate::view::theme::{
    ALPHA_HOVER, CONTROL_MD, ICON_MD, ICON_SM, RADIUS_SM, RADIUS_XS, SPACE_2XS, SPACE_LG, SPACE_MD,
    SPACE_SM, SPACE_XL,
};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, accent, dim, divider, fg_text, muted, red,
};
use crate::view::widgets::controls::ConfirmButton;
use crate::view::widgets::controls::{OVERFLOW_W, row_overflow};
use crate::view::widgets::{fixed_label, fixed_label_medium, hairline, is_hovered, spacer};
use lumen_i18n::Arg;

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
        // No rows yet is not "nothing found" while cold transcripts are still being read.
        let message = if state.history_search_pending() {
            crate::view::widgets::loading_pane(&tr("inspector.search.searching"), width, h)
        } else {
            crate::view::widgets::inline_empty(
                &tr("history.empty_title"),
                &tr("history.empty_hint"),
                width,
            )
        };
        blocks.push(
            col()
                .key("history.empty")
                .size(Size::Fixed(width), Size::Fixed(h))
                .center()
                .child(message),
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
        placeholder.clone()
    } else {
        query.clone()
    };
    let text_color = if query.is_empty() { dim() } else { fg_text() };
    let mut el = row()
        .key("history.search")
        .role("textbox")
        .focusable(true)
        .label(placeholder)
        .size(Size::Fixed(width), Size::Fixed(SEARCH_H))
        .fill(crate::view::settings::fields::control_fill())
        .border(crate::view::theme::control_border(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_XL, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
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
    /// What a press does; `None` opens the list of choices (a select).
    press: Option<fn(&mut State)>,
    /// The reset pill keeps its natural width; the others yield space.
    flexible: bool,
}

/// Width the pill needs: a select adds its chevron.
fn filter_pill_width(pill: &FilterPill) -> f32 {
    if pill.press.is_some() {
        pill_width(&pill.label, pill.min)
    } else {
        (text_width_px_weight(&pill.label, FS_SMALL, lumen_framework::FontWeight::Medium)
            + select::TRIGGER_CHROME_W)
            .ceil()
            .max(pill.min)
    }
}

/// Shrink the flexible pills (widest first) until the pills and their gaps fit `width`.
fn fit_filter_widths(pills: &[&FilterPill], width: f32) -> Vec<f32> {
    let mut widths: Vec<f32> = pills.iter().map(|pill| filter_pill_width(pill)).collect();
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
        line = line.child(match pill.press {
            Some(press) => {
                pill_button_capped(state, &pill.label, pill.key, pill.min, pill_w, pill.active)
                    .on_press(press)
            }
            None => {
                let key = pill.key;
                select::filter_button(state, key, &pill.label, pill_w)
                    .access(lumen_framework::AccessInfo::default().with_menu_popup())
                    .on_press(move |s: &mut State| s.open_row_menu(key))
            }
        });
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
    // Narrow: a picked value says which filter it belongs to. "All …" already does.
    let compact = width < 640.0;
    let ws_label = if compact && state.history_workspace_filter().is_some() {
        tr_args(
            "history.ws_filter",
            &[(
                "name",
                Arg::Str(&fit_text(&workspace, FS_SMALL, 80.0, false)),
            )],
        )
    } else {
        workspace
    };
    let model_label = if compact && state.history_model_filter().is_some() {
        tr_args(
            "history.model_filter",
            &[("name", Arg::Str(&fit_text(&model, FS_SMALL, 80.0, false)))],
        )
    } else {
        model
    };
    let pills = [
        FilterPill {
            label: ws_label,
            key: "history.filter.workspace",
            min: 150.0,
            active: state.history_workspace_filter().is_some(),
            press: None,
            flexible: true,
        },
        FilterPill {
            label: model_label,
            key: "history.filter.model",
            min: 140.0,
            active: state.history_model_filter().is_some(),
            press: None,
            flexible: true,
        },
        FilterPill {
            label: tr_args(
                "history.date_filter",
                &[("range", Arg::Str(&lumen_i18n::tr_source(range)))],
            ),
            key: "history.filter.range",
            min: 108.0,
            active: range != "All",
            press: None,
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
            press: Some(|s| {
                s.history_toggle_errors();
            }),
            flexible: true,
        },
        FilterPill {
            label: tr("history.reset"),
            key: "history.filter.reset",
            min: 64.0,
            active: false,
            press: Some(|s| {
                s.history_clear_filters();
            }),
            flexible: false,
        },
    ];
    // Reset shows only once there is something to reset.
    let filtered = !state.history_query().is_empty() || pills.iter().any(|pill| pill.active);
    let all: Vec<&FilterPill> = pills
        .iter()
        .filter(|pill| filtered || pill.key != "history.filter.reset")
        .collect();
    // A second row before any label is cut: "Model: A…" tells nothing.
    let natural = all.iter().map(|pill| filter_pill_width(pill)).sum::<f32>();
    if natural + FILTER_GAP * (all.len() - 1) as f32 <= width {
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
        .padding(Edges::xy(SPACE_LG, 0.0))
        .align(Align::Center)
        .gap(SPACE_SM)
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
        .child(
            ConfirmButton {
                key: "history.bulk.delete",
                label: &tr("history.delete_selected"),
                confirm: &tr("history.press_again"),
                armed,
                height: CONTROL_MD,
            }
            .build(state, |s: &mut State| {
                s.history_delete_selected_armed();
            }),
        )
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
    // Checkbox (24), ⋯ button, their gaps and the row padding.
    let text_w = (width - 24.0 - OVERFLOW_W - 2.0 * GAP - 2.0 * GAP - 4.0).max(40.0);
    let mut content = col()
        .size(Size::Fixed(text_w), Size::Fixed(52.0))
        .justify(Justify::Center)
        .gap(SPACE_2XS)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .align(Align::Center)
                .gap(SPACE_SM)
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
    // The whole text block is the row's Open target.
    let open_key = format!("history.open.{id}");
    let open_hovered = is_hovered(state, &open_key);
    let open_id = id.clone();
    let open = crate::view::widgets::press::Pressable::new(
        open_key,
        tr_args(
            "ui_polish.history.open_aria",
            &[("title", Arg::Str(&title)), ("meta", Arg::Str(&meta))],
        ),
    )
    .build(content.radius(RADIUS_SM), move |s: &mut State| {
        s.history_open(&open_id);
    });
    let more = row_overflow(state, &format!("history.more.{id}"), &title);
    row()
        .key(format!("history.row.{index}"))
        .size(Size::Fixed(width), Size::Fixed(ROW_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .align(Align::Center)
        .gap(GAP)
        .child(checkbox)
        .child(open)
        .child(more)
        .fill(if item.selected {
            t().accent
        } else if open_hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            t().panel_surface
        })
        .border(t().border, 1.0)
        .radius(RADIUS_MD)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Set `LUMEN_CROPS_DIR` to also write the page at 2x in both themes.
    #[test]
    fn a_pending_search_shows_loading_instead_of_no_results() {
        for dark in [false, true] {
            for pending in [false, true] {
                let dir = lumen_common::testutil::short_temp_dir();
                let mut state = State::new_with_data_dir(dir.join("data"));
                state.set_theme(dark);
                state.history_set_query("no such words");
                if pending {
                    state.hold_history_search_pending();
                }
                let runtime = lumen_framework::render_scene(
                    &crate::app_spec(),
                    state,
                    Some("history"),
                    (1100.0, 700.0),
                    1.0,
                )
                .expect("renders the history scene");
                let tree = runtime.tree_text();
                assert_eq!(tree.contains(&tr("inspector.search.searching")), pending);
                assert_eq!(tree.contains(&tr("history.empty_title")), !pending);
                let Some(out) = lumen_common::proc::login_env::var_os("LUMEN_CROPS_DIR") else {
                    continue;
                };
                let shot = lumen_framework::render::render_headless(
                    &runtime.scene().scaled_for_render(2.0),
                    2200,
                    1400,
                )
                .expect("renders offscreen");
                let name = format!(
                    "history-{}-{}.png",
                    if pending { "searching" } else { "empty" },
                    if dark { "dark" } else { "light" }
                );
                lumen_framework::render::write_png(std::path::PathBuf::from(out).join(name), &shot)
                    .expect("writes the frame");
            }
        }
        crate::theme_tokens::set_dark(true);
    }
}
