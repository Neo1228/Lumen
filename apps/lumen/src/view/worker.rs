//! Background-agent (worker) views: the sheet overlay with a run's output and the transcript row of a run.

use crate::icons::{self, AppIcon};
use crate::state::{AgentRun, RunState};
use crate::theme_tokens::SPACE_XL_PLUS;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{HAIRLINE, SPACE_2XL_PLUS};
use crate::theme_tokens::{SPACE_2XL, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::chat::blocks::build_markdown_items;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::agents::run_state_color;
use crate::view::text::{fit_text, fit_text_owned, format_duration, format_tokens, text_width_px};
use crate::view::theme::{
    ALPHA_ROW_HOVER, FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_SM, SHEET_SCRIM_ALPHA, dim,
    edges, fg_body, fg_text, muted, over,
};
use crate::view::theme::{ICON_LG, ICON_XS};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    ScrollThumb, dot, fixed_label, fixed_label_medium, fixed_label_semibold, hairline, is_hovered,
    modal_overlay, scrim, scroll_thumb, small_button_with_icon, spacer, thumb_len,
};
use lumen_i18n::Arg;

pub(super) fn worker_sheet_overlay(state: &State, card_w: f32, card_h: f32, body_h: f32) -> El {
    let Some(id) = state.panels().worker_sheet else {
        return col().size(Size::Fixed(0.0), Size::Fixed(0.0));
    };
    let Some(run) = state.agents().iter().find(|run| run.id == id) else {
        return col().size(Size::Fixed(0.0), Size::Fixed(0.0));
    };
    // Whole pixels: the card bottom is on the grid, so a whole height keeps the top there too.
    let sheet_h = (body_h * 0.80)
        .max(320.0)
        .min(body_h.max(320.0))
        .min(card_h - 8.0)
        .floor();
    let top = (card_h - sheet_h).max(0.0);
    let title_raw = format!("{} #{}", lumen_i18n::tr_source(run.role.label()), run.id);
    let output = if run.output.trim().is_empty() {
        run.detail.as_str()
    } else {
        run.output.as_str()
    };
    // `NativeChatSubagentSheet`: `rounded-t-[14px] border-t border-chat-composer-border bg-chat-sheet`
    // (the foreground at 3% over the chat canvas in dark, the canvas itself in light).
    let sheet_fill = if t().dark {
        crate::theme_tokens::mix(t().foreground, t().chat_canvas, 3.0)
    } else {
        t().chat_canvas
    };
    let sheet = col()
        .key("worker.sheet.panel")
        .enter(crate::view::widgets::enter::worker_sheet(
            "worker.sheet.panel",
        ))
        .role("dialog")
        .label(tr_args(
            "chat.worker.aria",
            &[("title", Arg::Str(&title_raw))],
        ))
        .size(Size::Fixed(card_w), Size::Fixed(sheet_h))
        .absolute(0.0, top)
        .fill(sheet_fill)
        .border(over(t().chat_composer_border, sheet_fill), 1.0)
        .radius_top(14.0)
        .clip_rounded()
        .padding(Edges::all(HAIRLINE))
        .gap(0.0)
        .on_press(|_s: &mut State| {})
        .child(worker_sheet_header(state, run, &title_raw, card_w))
        // `border-b border-border/60`.
        .child(hairline(
            crate::view::theme::wash(t().border, { (f32::from(t().border.a) * 0.6) as u8 }),
            1.0,
        ))
        .child(worker_sheet_output(state, output, card_w, sheet_h));
    let scrim_el = scrim(
        "worker.sheet.scrim",
        &tr("chat.worker.dismiss"),
        card_w,
        card_h,
        SHEET_SCRIM_ALPHA,
        |s: &mut State| s.close_worker_sheet(),
    );
    modal_overlay(card_w, card_h, scrim_el, sheet)
}

/// A run state in the interface language.
fn run_state_word(state: RunState) -> String {
    match state {
        RunState::Running => tr("chat.worker.state.working"),
        RunState::Done => tr("chat.worker.state.completed"),
        RunState::Failed => tr("chat.worker.state.failed"),
        RunState::Cancelled => tr("chat.worker.state.stopped"),
    }
}

/// Sheet header: `py-2 pr-2 pl-4`, a `h-6` title row (state dot, title, Stop, close) over a `h-4`
/// 12px faint state line.
fn worker_sheet_header(state: &State, run: &AgentRun, title_raw: &str, card_w: f32) -> El {
    let id = run.id;
    let status_color = run_state_color(run.status);
    // `sayNativeChatSubagentStateHeading` + the elapsed/tokens tail of `NativeChatSubagentSheetHeader`.
    let state_word = run_state_word(run.status);
    let duration = format_duration(u64::from(run.elapsed()));
    let tokens = format_tokens(run.tokens);
    let meta_raw = tr_args(
        "chat.worker.meta",
        &[
            ("state", Arg::Str(&state_word)),
            ("duration", Arg::Str(&duration)),
            ("tokens", Arg::Str(&tokens)),
        ],
    );
    let active = run.status.is_active();
    let inner_w = (card_w - 2.0).max(120.0);
    let stop_w = if active { 66.0 + 4.0 } else { 0.0 };
    let title_budget = (inner_w - 16.0 - 8.0 - 16.0 - stop_w - 24.0).max(40.0);
    let title = fit_text(title_raw, FS_BODY, title_budget, true);
    let meta = fit_text(
        &meta_raw,
        FS_SMALL,
        (inner_w - 16.0 - 8.0 - 18.0).max(40.0),
        false,
    );
    col()
        .size(Size::Grow(1.0), Size::Fixed(56.0))
        .padding(edges(SPACE_2XL, SPACE_MD, SPACE_MD, SPACE_MD))
        .gap(0.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(24.0))
                .align(Align::Center)
                .gap(SPACE_SM)
                .child(
                    row()
                        .size(Size::Fixed(10.0), Size::Fixed(24.0))
                        .center()
                        .child(dot(status_color)),
                )
                .child(fixed_label_semibold(
                    &title,
                    FS_BODY,
                    t().chat_foreground_strong,
                    20.0,
                ))
                .child(spacer())
                .then_if(active, |row_el| {
                    row_el.child(
                        small_button_with_icon(
                            state,
                            &tr("chat.worker.stop"),
                            AppIcon::Stop,
                            &format!("worker.sheet.stop.{}", run.id),
                            66.0,
                        )
                        .label(tr("chat.worker.stop_subagent"))
                        .on_press(move |s: &mut State| {
                            s.cancel_agent(id);
                        }),
                    )
                })
                .child(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        "worker.sheet.close",
                        &tr("chat.worker.close"),
                        icons::svg(AppIcon::Close),
                    )
                    .icon_size(ICON_LG)
                    .ink(if is_hovered(state, "worker.sheet.close") {
                        t().accent_foreground
                    } else {
                        muted()
                    })
                    .fill(if is_hovered(state, "worker.sheet.close") {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(crate::theme_tokens::SHELL_CARD_RADIUS),
                    |s: &mut State| s.close_worker_sheet(),
                )),
        )
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(16.0))
                .padding(edges(SPACE_2XL_PLUS, 0.0, 0.0, 0.0))
                .child(fixed_label(&meta, FS_SMALL, dim(), 16.0)),
        )
}

/// The scrollable output area with its thumb; records the content height for wheel clamping.
fn worker_sheet_output(state: &State, output: &str, card_w: f32, sheet_h: f32) -> El {
    let output_h = (sheet_h - 2.0 - 57.0 - 18.0).max(40.0);
    // The subagent's reply is markdown (`**bold**`, `code`, fenced blocks): lay it out with the
    // transcript's block builder instead of showing the source verbatim.
    let blocks = crate::markdown::parse_blocks(output);
    let items = build_markdown_items(
        state,
        &blocks,
        (card_w - 48.0).max(80.0),
        FS_LABEL,
        fg_body(),
    );
    let output_total: f32 = items.iter().map(|(h, _)| *h).sum();
    let max_output_scroll = (output_total - output_h).max(0.0);
    state.set_worker_sheet_content_height(output_total, output_h);
    let scroll = state
        .scroll()
        .worker_sheet_scroll
        .clamp(0.0, max_output_scroll);
    let mut body_col = col()
        .size(
            Size::Fixed((card_w - 32.0).max(80.0)),
            Size::Fixed(output_total.max(1.0)),
        )
        .gap(0.0);
    for (_, el) in items {
        body_col = body_col.child(el);
    }
    let output_w = (card_w - 32.0).max(80.0);
    let mut output_view = col()
        .size(Size::Fixed(output_w), Size::Fixed(output_h))
        .clip()
        .child(body_col.absolute(0.0, -scroll));
    if max_output_scroll > 0.0 {
        let thumb_h = thumb_len(output_h, output_h, output_total);
        let thumb_y = (output_h - thumb_h) * (scroll / max_output_scroll);
        output_view = output_view.child(scroll_thumb(
            ScrollThumb::Sleek,
            (output_w - 12.0).max(0.0),
            0.0,
            output_h,
            thumb_h,
            thumb_y,
        ));
    }
    row()
        .size(Size::Grow(1.0), Size::Fixed(output_h + 8.0))
        .padding(edges(SPACE_XL_PLUS + HAIRLINE, SPACE_MD, 0.0, 0.0))
        .child(output_view)
}

pub(super) fn subagent_row(run: &AgentRun, chat_w: f32, state: &State) -> El {
    let key = format!("worker.row.{}", run.id);
    let hovered = is_hovered(state, &key);
    let active = run.status.is_active();
    let status_color = run_state_color(run.status);
    let role = lumen_i18n::tr_source(run.role.label());
    let role = role.as_str();
    let role_w = text_width_px(role, FS_TINY, false) + 1.0;
    let stop_w = if active { 24.0 } else { 0.0 };
    let gaps = if active { 40.0 } else { 32.0 };
    let available = (chat_w - 12.0 - 6.0 - role_w - stop_w - gaps).max(60.0);
    let duration = format_duration(u64::from(run.elapsed()));
    let tokens = format_tokens(run.tokens);
    let meta = tr_args(
        "chat.worker.meta",
        &[
            ("state", Arg::Str(&run_state_word(run.status))),
            ("duration", Arg::Str(&duration)),
            ("tokens", Arg::Str(&tokens)),
        ],
    );
    // `fit_text` keeps a 3 % margin, so ask for that much more than the text measures.
    let meta_nat = (text_width_px(&meta, FS_TINY, false) / 0.97).ceil() + 1.0;
    let meta_budget = (available - 60.0).max(24.0).min(meta_nat);
    let meta_fit = fit_text_owned(meta, FS_TINY, meta_budget, false);
    let meta_w = text_width_px(&meta_fit, FS_TINY, false) + 1.0;
    let title = fit_text(&run.title, FS_SMALL, (available - meta_w).max(40.0), false);
    let stop_key = format!("worker.stop.{}", run.id);
    let id = run.id;
    let mut row_el =
        crate::view::widgets::press::Pressable::new(key, format!("{} {}", role, run.title)).build(
            row()
                .size(Size::Fixed(chat_w), Size::Fixed(34.0))
                .radius(RADIUS_SM)
                .padding(Edges::xy(SPACE_SM, SPACE_XS))
                .gap(SPACE_MD)
                .align(Align::Center)
                .child(dot(status_color)),
            move |s: &mut State| s.open_worker_sheet(id),
        );
    if hovered {
        row_el = row_el.fill(fg_u8(ALPHA_ROW_HOVER));
    }
    row_el = row_el
        .child(fixed_label_medium(role, FS_TINY, muted(), 15.0))
        .child(fixed_label(&title, FS_SMALL, fg_text(), 17.0))
        .child(spacer())
        .child(fixed_label(&meta_fit, FS_TINY, dim(), 15.0));
    if active {
        row_el = row_el.child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &stop_key,
                &tr("chat.worker.stop_subagent"),
                icons::svg(AppIcon::Stop),
            )
            .icon_size(ICON_XS)
            .ink(muted())
            .radius(RADIUS_SM),
            move |s: &mut State| {
                s.cancel_agent(id);
            },
        ));
    }
    row_el
}
