//! Session history page, agent CLI mode: the mode tabs, the source filter and the rows for
//! sessions the external agent CLIs keep on disk, each with Resume, Import and Copy.

use crate::state::{CliSessionRow, State};
use crate::view::i18n::{tr, tr_args};
use crate::view::pages::{pill_button, pill_width};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_tokens, short_time_ago};
use crate::view::theme::{
    CONTROL, FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, SPACE_MD,
    SPACE_SM, SPACE_XS, cyan, dim, divider, fg_text, muted,
};
use crate::view::widgets::text_line as line;
use crate::view::widgets::{fixed_label, fixed_label_medium, hairline, spacer};
use lumen_i18n::Arg;

const MODE_H: f32 = CONTROL;
const FILTER_H: f32 = CONTROL;
const ROW_H: f32 = 60.0;
const ROW_H_STACKED: f32 = ROW_H + SPACE_MD + SPACE_XS + CONTROL;
const ROW_TEXT_MIN: f32 = 160.0;
const GAP: f32 = SPACE_MD;

/// Height of the mode tab row.
pub(super) const MODE_ROW_H: f32 = MODE_H;

/// The Chats / Agent CLI sessions tabs above the search field.
pub(super) fn mode_row(state: &State, width: f32) -> El {
    let cli = state.history_cli_mode();
    row()
        .key("history.modes")
        .role("group")
        .size(Size::Fixed(width), Size::Fixed(MODE_H))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(
            pill_button(
                state,
                &tr("chat_agents.history_cli.tab_chats"),
                "history.mode.chats",
                72.0,
                !cli,
            )
            .role("radio")
            .checked(!cli)
            .on_press(|s: &mut State| s.set_history_cli_mode(false)),
        )
        .child(
            pill_button(
                state,
                &tr("chat_agents.history_cli.tab_cli"),
                "history.mode.cli",
                150.0,
                cli,
            )
            .role("radio")
            .checked(cli)
            .on_press(|s: &mut State| s.set_history_cli_mode(true)),
        )
}

/// Everything below the search field in CLI mode, and its height.
pub(super) fn cli_blocks(state: &State, width: f32) -> (Vec<El>, f32) {
    let mut blocks: Vec<El> = Vec::new();
    let mut total = 0.0_f32;
    let enabled = state.history_cli_enabled_sources();

    let source_label = state.history_cli_source().map_or_else(
        || tr("chat_agents.history_cli.all_sources"),
        |source| source.label().to_owned(),
    );
    let filters = row()
        .key("history.cli.filters")
        .size(Size::Fixed(width), Size::Fixed(FILTER_H))
        .align(Align::Center)
        .gap(SPACE_SM)
        .child(
            pill_button(
                state,
                &source_label,
                "history.cli.source",
                120.0,
                state.history_cli_source().is_some(),
            )
            .on_press(|s: &mut State| s.history_cli_cycle_source()),
        )
        .child(
            pill_button(
                state,
                &tr("chat_agents.history_cli.refresh"),
                "history.cli.refresh",
                80.0,
                false,
            )
            .on_press(|s: &mut State| s.history_cli_refresh()),
        )
        .child(spacer())
        .child(
            pill_button(
                state,
                &tr("chat_agents.history_cli.settings"),
                "history.cli.settings",
                84.0,
                false,
            )
            .on_press(|s: &mut State| {
                s.show_settings_anchor(crate::state::SettingsPane::Usage, "usage-source-claude")
            }),
        );
    blocks.push(filters);
    total += FILTER_H + GAP;

    let notice = state.agent_history_notice().to_owned();
    if !notice.is_empty() {
        blocks.push(
            row()
                .key("history.cli.notice")
                .size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL))
                .align(Align::Center)
                .child(fixed_label(
                    &fit_text(&notice, FS_CAPTION, width - 8.0, false),
                    FS_CAPTION,
                    dim(),
                    LINE_H_SMALL,
                )),
        );
        total += LINE_H_SMALL + GAP;
    }
    blocks.push(hairline(divider(), 1.0));
    total += 1.0 + GAP;

    let rows = state.history_cli_rows();
    if rows.is_empty() {
        let (title, hint) = if enabled.is_empty() {
            (
                "chat_agents.history_cli.off_title",
                "chat_agents.history_cli.off_hint",
            )
        } else if state.history_query().trim().is_empty() {
            (
                "chat_agents.history_cli.empty_title",
                "chat_agents.history_cli.empty_hint",
            )
        } else {
            (
                "chat_agents.history_cli.empty_title",
                "chat_agents.history_cli.no_match",
            )
        };
        let h = 120.0;
        let mut empty = col()
            .key("history.cli.empty")
            .size(Size::Fixed(width), Size::Fixed(h))
            .center()
            .gap(SPACE_XS)
            .child(fixed_label_medium(
                &fit_text(&tr(title), FS_BODY, width - 16.0, false),
                FS_BODY,
                fg_text(),
                LINE_H_BODY,
            ))
            .child(fixed_label(
                &fit_text(&tr(hint), FS_SMALL, width - 16.0, false),
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            ));
        if let Some((open, _)) = crate::view::settings::fields::open_pane_button(
            state,
            "history.cli.open_pane",
            &tr(hint),
            24.0,
        ) {
            empty = empty.child(open);
        }
        blocks.push(empty);
        total += h;
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let stacked = row_stacked(width);
        for item in &rows {
            blocks.push(session_row(state, width, item, now, stacked));
            total += if stacked { ROW_H_STACKED } else { ROW_H } + GAP;
        }
    }
    (blocks, total)
}

fn action_widths() -> [f32; 3] {
    [
        pill_width(&tr("chat_agents.history_cli.resume"), 64.0),
        pill_width(&tr("chat_agents.history_cli.import"), 64.0),
        pill_width(&tr("chat_agents.history_cli.copy"), 52.0),
    ]
}

fn row_stacked(width: f32) -> bool {
    let actions_w = action_widths().iter().sum::<f32>() + 3.0 * 2.0 * 3.0;
    width - actions_w - 28.0 < ROW_TEXT_MIN
}

fn session_row(state: &State, width: f32, item: &CliSessionRow, now: u64, stacked: bool) -> El {
    let index = item.index;
    let title = if item.title.trim().is_empty() {
        tr("chat_agents.history_cli.untitled")
    } else {
        item.title.trim().to_owned()
    };
    let model = if item.model.is_empty() {
        tr("chat_agents.history_cli.unknown_model")
    } else {
        item.model.clone()
    };
    let age = short_time_ago(item.updated, now);
    let meta = tr_args(
        "chat_agents.history_cli.row_meta",
        &[
            ("source", Arg::Str(item.source.label())),
            ("model", Arg::Str(&model)),
            ("messages", Arg::Usize(item.messages)),
            ("tokens", Arg::Str(&format_tokens(item.tokens))),
            ("age", Arg::Str(&age)),
        ],
    );
    let second = if !item.preview.is_empty() {
        item.preview.clone()
    } else {
        item.cwd.clone()
    };
    let actions_w = action_widths().iter().sum::<f32>() + 3.0 * 2.0 * 3.0;
    let text_w = if stacked {
        width - 28.0
    } else {
        width - actions_w - 28.0
    };
    let content = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(LINE_H_BODY + 2.0 * LINE_H_SMALL),
        )
        .justify(Justify::Center)
        .gap(0.0)
        .child(fixed_label_medium(
            &fit_text(&title, FS_BODY, text_w, false),
            FS_BODY,
            fg_text(),
            LINE_H_BODY,
        ))
        .child(line(
            fit_text(&second, FS_SMALL, text_w, false),
            FS_SMALL,
            muted(),
            LINE_H_SMALL,
        ))
        .child(line(
            fit_text(&meta, FS_CAPTION, text_w, false),
            FS_CAPTION,
            cyan(),
            LINE_H_SMALL,
        ));
    let actions = row()
        .size(Size::Fixed(actions_w), Size::Fixed(CONTROL))
        .align(Align::Center)
        .justify(Justify::End)
        .gap(SPACE_SM)
        .child(
            pill_button(
                state,
                &tr("chat_agents.history_cli.resume"),
                &format!("history.cli.resume.{index}"),
                64.0,
                false,
            )
            .on_press(move |s: &mut State| {
                let _ = s.history_cli_resume(index);
            }),
        )
        .child(
            pill_button(
                state,
                &tr("chat_agents.history_cli.import"),
                &format!("history.cli.import.{index}"),
                64.0,
                false,
            )
            .on_press(move |s: &mut State| {
                let _ = s.history_cli_import(index);
            }),
        )
        .child(
            pill_button(
                state,
                &tr("chat_agents.history_cli.copy"),
                &format!("history.cli.copy.{index}"),
                52.0,
                false,
            )
            .on_press(move |s: &mut State| {
                let _ = s.copy_agent_session_resume(index);
            }),
        );
    let shell = if stacked {
        col()
            .key(format!("history.cli.row.{index}"))
            .size(Size::Fixed(width), Size::Fixed(ROW_H_STACKED))
            .padding(Edges::xy(SPACE_MD, SPACE_MD))
            .gap(SPACE_XS)
            .child(content)
            .child(
                row()
                    .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL))
                    .justify(Justify::End)
                    .child(actions),
            )
    } else {
        row()
            .key(format!("history.cli.row.{index}"))
            .size(Size::Fixed(width), Size::Fixed(ROW_H))
            .padding(Edges::xy(SPACE_MD, 0.0))
            .align(Align::Center)
            .gap(SPACE_MD)
            .child(content)
            .child(actions)
    };
    shell
        .fill(t().surface_raised)
        .border(t().border_raised, 1.0)
        .radius(RADIUS_MD)
}
