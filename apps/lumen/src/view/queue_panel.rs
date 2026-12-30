//! Queued-prompt cards above the chat composer: every prompt waiting behind the running turn
//! gets a row with send-now, edit, move and remove actions.

use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::theme_tokens::{SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS};
use crate::view::chat::metrics::format_usd;
use crate::view::chat::tools::tool_row_target;
use crate::view::composer::{composer_offers_stop, composer_row_height};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, humanize_tool, text_width_px};
use crate::view::theme::{FS_BODY, FS_SMALL, dim, edges, fg_text, muted};
use crate::view::theme::{ICON_LG, ICON_SM, RADIUS_SM};
use crate::view::todo_panel::{TODO_CLOSED_H, TODO_ROW_H, todo_expanded};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::enter::{self, Side};
use crate::view::widgets::{ghost_hover_fill, icon_button, is_hovered, spacer};
use lumen_i18n::Arg;

/// Height of one queue row (`py-1` around a 13px line at 20px leading, plus the 8px row padding).
const ROW_H: f32 = 36.0;
/// Header line height (`h-8`).
const HEADER_H: f32 = 32.0;
/// Full row cap (`NativeChatQueuedMessageList`): up to six rows before "+N more".
const MAX_ROWS: usize = 6;
/// Height of the "+N more" button row.
const MORE_H: f32 = 28.0;
/// Gap under the tray.
const GAP_BELOW: f32 = SPACE_XS;
/// The transcript keeps this much while the pane allows it: the trays give up rows for it.
const TRANSCRIPT_MIN_H: f32 = 120.0;
/// One transcript line, which the trays leave wherever the pane allows it.
const TRANSCRIPT_LINE_H: f32 = 24.0;
/// The room a waiting card is left before the trays.
const CARD_MIN_H: f32 = 200.0;
/// Detail key that folds the list (the header chevron).
const FOLD_KEY: &str = "chat.queue.folded";
/// Detail key that lists every row instead of the first few.
const ALL_KEY: &str = "chat.queue.all";

/// lucide `send` (paper plane) for the send-now action while no turn runs.
const SEND_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z"/><path d="m21.854 2.147-10.94 10.939"/></svg>"#;

/// What sits between the transcript and the composer of a chat pane, sized so that the composer
/// stays whole: a tray gives up rows, then itself, before anything covers it.
#[derive(Clone, Copy, Default)]
pub(in crate::view) struct Trays {
    /// The tasks card.
    pub(in crate::view) todo_h: f32,
    /// Lines of the open tasks list, its pager included.
    pub(in crate::view) todo_lines: usize,
    pub(in crate::view) queue_h: f32,
    /// Queued prompts the window has room for; 0 while only the header fits.
    pub(in crate::view) queue_fit: usize,
    /// First listed prompt and how many are listed.
    pub(in crate::view) queue_first: usize,
    pub(in crate::view) queue_rows: usize,
    /// The running-turn line.
    pub(in crate::view) turn_h: f32,
}

impl Trays {
    pub(in crate::view) fn total(&self) -> f32 {
        self.todo_h + self.queue_h + self.turn_h
    }
}

/// The page of a long list: how many "more" presses are in effect.
pub(in crate::view) fn page(state: &State, prefix: &str) -> usize {
    (1..)
        .take_while(|page| state.is_detail_expanded(&format!("{prefix}{page}")))
        .count()
}

/// Back to the first page of a paged list.
pub(in crate::view) fn first_page(state: &mut State, prefix: &str) {
    for n in (1..=page(state, prefix)).rev() {
        state.toggle_details(format!("{prefix}{n}"));
    }
}

/// Lines of `line_h` that fit in `room`; where not all `count` do, one of `pager_h` goes to the
/// line that leads to the rest.
fn lines_in(room: f32, count: usize, line_h: f32, pager_h: f32) -> usize {
    let whole = (room.max(0.0) / line_h).floor() as usize;
    if whole >= count {
        count
    } else {
        ((room - pager_h).max(0.0) / line_h).floor() as usize
    }
}

/// The trays of a chat pane `pane_h` tall whose lane is `lane_w` wide. The composer comes first,
/// then the running-turn line, the queue's header, the tasks card, their rows, and the
/// transcript's 120 px, which the rows give way to.
pub(in crate::view) fn trays(state: &State, lane_w: f32, pane_h: f32) -> Trays {
    let mut trays = Trays::default();
    let card = if state.visible_approvals().is_empty() {
        0.0
    } else {
        CARD_MIN_H
    };
    let composer = composer_row_height(state, lane_w, pane_h);
    let mut left = pane_h - composer;
    let turn = turn_line_height(state);
    if left >= turn {
        trays.turn_h = turn;
        left -= turn;
    }
    left -= card;
    let queued = state.chat_queued_count();
    if queued > 0 && left >= HEADER_H + GAP_BELOW {
        trays.queue_h = HEADER_H + GAP_BELOW;
        left -= trays.queue_h;
    }
    let tasks = state.todos().len();
    if tasks > 0 && left >= TODO_CLOSED_H {
        trays.todo_h = TODO_CLOSED_H;
        left -= TODO_CLOSED_H;
    }
    // Rows aim to leave the transcript its floor, and get at least one where a line of it stays.
    let spare = left - TRANSCRIPT_MIN_H;
    if trays.queue_h > 0.0 && !state.is_detail_expanded(FOLD_KEY) {
        let mut fit = lines_in(spare, queued, ROW_H, MORE_H);
        if fit == 0 && left - TRANSCRIPT_LINE_H >= ROW_H + MORE_H {
            fit = 1;
        }
        trays.queue_fit = fit;
        let (first, rows) = if state.is_detail_expanded(ALL_KEY) && fit > 0 {
            let first = (page(state, PAGE_KEY) * fit).min((queued - 1) / fit * fit);
            (first, fit.min(queued - first))
        } else {
            (0, queued.min(MAX_ROWS.min(fit)))
        };
        trays.queue_first = first;
        trays.queue_rows = rows;
        let more = if rows > 0 && queued > rows {
            MORE_H
        } else {
            0.0
        };
        let used = rows as f32 * ROW_H + more;
        trays.queue_h += used;
        left -= used;
    }
    if trays.todo_h > 0.0 && todo_expanded(state) {
        let room = left - TRANSCRIPT_MIN_H;
        let mut lines = lines_in(room, tasks, TODO_ROW_H, 0.0);
        if lines < tasks.min(2) && left - TRANSCRIPT_LINE_H >= 2.0 * TODO_ROW_H {
            lines = tasks.min(2);
        }
        // One line alone could only be the pager.
        trays.todo_lines = if lines < tasks && lines < 2 { 0 } else { lines };
        trays.todo_h += trays.todo_lines as f32 * TODO_ROW_H;
    }
    trays
}

/// Height of the running-turn line.
const TURN_LINE_H: f32 = 24.0;

/// Page keys of the queue: each press of "more" past the window's room adds one.
const PAGE_KEY: &str = "chat.queue.page.";

/// Below this window height an approval card drops its optional rows to keep the request.
pub(in crate::view) const SHORT_WINDOW_H: f32 = 440.0;

/// Height the running-turn line wants above the composer: 0 while no turn runs, and while a
/// card waits for the answer, which already says so.
fn turn_line_height(state: &State) -> f32 {
    let card_says_it = !state.visible_approvals().is_empty()
        && (state.turn_waits_for_you() || state.panels().viewport.1 < SHORT_WINDOW_H);
    if state.turn_activity().is_some() && !card_says_it {
        TURN_LINE_H
    } else {
        0.0
    }
}

/// "Running tests · 2m 10s · cargo test": the current step in plain words, how long the turn
/// has run and what the step is on. A turn gone quiet says so and offers a way on.
pub(in crate::view) fn turn_line(state: &State, chat_w: f32) -> El {
    let width = chat_w.max(160.0);
    let Some((secs, step)) = state.turn_activity() else {
        return row().size(Size::Grow(1.0), Size::Fixed(0.0));
    };
    if let Some(quiet) = state.turn_stalled_secs() {
        return stalled_line(state, width, quiet);
    }
    let duration = crate::view::text::format_duration(secs.max(1));
    let mut target = String::new();
    let mut parts = if state.turn_waits_for_you() {
        vec![tr("ui_polish.step.waiting"), duration]
    } else if let Some((name, detail)) = step {
        let (words, on) = plain_step(&name, &detail);
        target = on;
        vec![words, duration]
    } else {
        vec![tr_args(
            "chat_agents.turn.working_for",
            &[("duration", Arg::Str(&duration))],
        )]
    };
    // Before the target, which is what a narrow line cuts.
    parts.extend(state.turn_cost_usd().map(format_usd));
    parts.extend((!target.is_empty()).then_some(target));
    let text = parts.join(" · ");
    let shown = fit_text(&text, FS_SMALL, width - 16.0, false);
    turn_row(width, text).child(
        El::text(shown, FS_SMALL, muted())
            .fit_content()
            .height(Size::Fixed(16.0)),
    )
}

fn turn_row(width: f32, label: String) -> El {
    row()
        .key("chat.turn.activity")
        .role("status")
        .label(label)
        .size(Size::Fixed(width), Size::Fixed(TURN_LINE_H))
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .align(Align::Center)
}

/// Nothing has happened for a while: say so, with the two ways out.
fn stalled_line(state: &State, width: f32, quiet: u64) -> El {
    let text = tr_args(
        "ui_polish.stall.title",
        &[(
            "duration",
            Arg::Str(&crate::view::text::format_duration(quiet)),
        )],
    );
    let button = |key: &str, label: String, press: fn(&mut State)| {
        let width = (text_width_px(&label, FS_SMALL, true) + 20.0).ceil();
        let el = Button::new(
            ButtonSpec::new(key, &label)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm24)
                .width(width),
        )
        .on_press(press)
        .build(state);
        (el, width)
    };
    let (steer, steer_w) = button(
        "chat.turn.steer",
        tr("ui_polish.stall.steer"),
        State::steer_stalled_turn,
    );
    // The composer's round button is already Stop, except while a draft makes it Queue.
    let stop = (!composer_offers_stop(state))
        .then(|| button("chat.turn.stop", tr("ui_polish.stall.stop"), State::stop));
    let buttons_w = steer_w + stop.as_ref().map_or(0.0, |(_, stop_w)| stop_w + SPACE_MD);
    let shown = fit_text(&text, FS_SMALL, width - 16.0 - buttons_w - SPACE_MD, false);
    // The name leaves the duration out: it changes every second and would be said again.
    let mut line = turn_row(width, tr("ui_polish.stall.label"))
        .gap(SPACE_MD)
        .child(
            El::text(shown, FS_SMALL, t().warning_text)
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
        .child(steer);
    if let Some((stop, _)) = stop {
        line = line.child(stop);
    }
    line
}

/// The running call in words anyone reads, and what it is on. Internal tool names never show.
fn plain_step(name: &str, detail: &str) -> (String, String) {
    use icons::ToolCategory as C;
    let category = icons::tool_category(name);
    let target = tool_row_target(category, name, detail);
    let using = |tool: String| tr_args("ui_polish.step.tool", &[("tool", Arg::Str(&tool))]);
    let words = match category {
        C::Command if runs_tests(&target) => tr("ui_polish.step.testing"),
        C::Command => tr("ui_polish.step.command"),
        C::Read | C::ListFiles => tr("ui_polish.step.reading"),
        C::Search => tr("ui_polish.step.searching"),
        C::FileChange => tr("ui_polish.step.editing"),
        C::WebSearch | C::WebFetch => tr("ui_polish.step.web"),
        C::SubAgent => tr("ui_polish.step.helper"),
        C::Mcp | C::TodoList | C::Other => using(
            match name
                .strip_prefix("mcp__")
                .and_then(|rest| rest.split_once("__"))
            {
                Some((server, tool)) => [server, tool].join(" / "),
                None => humanize_tool(name),
            },
        ),
    };
    (words, target)
}

/// Whether a command line runs a test suite.
fn runs_tests(command: &str) -> bool {
    command.split_whitespace().any(|word| {
        matches!(word, "test" | "nextest" | "pytest" | "jest" | "vitest") || word.ends_with(":test")
    })
}

/// Whether the pointer is over row `index` or one of its tool buttons.
fn row_hovered(state: &State, index: usize) -> bool {
    let Some(key) = state.input().hovered else {
        return false;
    };
    let Some(rest) = key.strip_prefix("queue.") else {
        return false;
    };
    rest.rsplit_once('.')
        .is_some_and(|(_, tail)| tail.parse::<usize>() == Ok(index))
}

/// Motion identity of queued row `index`: the prompt it shows, not its position. Equal prompts are
/// told apart by their order.
fn row_identity(cards: &[crate::state::QueuedCard], index: usize) -> String {
    let card = &cards[index];
    let nth = cards[..index].iter().filter(|other| *other == card).count();
    format!(
        "queue.item:{}:{}:{}:{nth}",
        card.chat.as_deref().unwrap_or_default(),
        card.full.len(),
        card.preview
    )
}

/// "+N more" under the rows: it opens the list, and where the window cannot hold it all, turns
/// to the next page and at last back to the start.
fn more_button(state: &State, trays: &Trays, total: usize) -> El {
    let open = state.is_detail_expanded(ALL_KEY);
    let shown = trays.queue_rows;
    let next = trays.queue_first + shown;
    let label = if next < total {
        tr_args("chat.queue.more", &[("n", Arg::Usize(total - next))])
    } else {
        tr("chat.queue.start")
    };
    // Opening a list the window already cuts short shows the same rows, so it turns the page too.
    let turns = open || trays.queue_fit <= shown;
    let turn_page = page(state, PAGE_KEY) + 1;
    let spec = ButtonSpec::new("queue.more", &label)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm24)
        .width((text_width_px(&label, FS_SMALL, true) + 12.0).ceil())
        .radius(RADIUS_SM)
        .fill(if is_hovered(state, "queue.more") {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        });
    Button::new(spec)
        .on_press(move |s: &mut State| {
            if next >= total {
                first_page(s, PAGE_KEY);
                s.toggle_details(ALL_KEY.to_owned());
                return;
            }
            if !open {
                s.toggle_details(ALL_KEY.to_owned());
            }
            if turns {
                s.toggle_details(format!("{PAGE_KEY}{turn_page}"));
            }
        })
        .build(state)
}

/// The queue tray, or a zero-height spacer when nothing is queued. It sits on the canvas with no
/// card: a fold header, one row per prompt with a Steer button (send now), tools on hover.
pub(in crate::view) fn queue_panel(state: &State, chat_w: f32, trays: &Trays) -> El {
    let cards = state.chat_queue_cards();
    if cards.is_empty() || trays.queue_h <= 0.0 {
        return row().size(Size::Grow(1.0), Size::Fixed(0.0));
    }
    let height = trays.queue_h;
    let tray_w = chat_w.max(160.0);
    let total = cards.len();
    let (first, shown_rows) = (trays.queue_first, trays.queue_rows);
    let header = queue_header(state, trays, total, tray_w);
    let mut tray = col()
        .key("chat.queue")
        .role("list")
        .label(tr("chat.queue.list"))
        .enter(enter::panel("chat.queue", Side::Top))
        .size(Size::Fixed(tray_w), Size::Fixed(height - GAP_BELOW))
        .gap(0.0)
        .child(header);
    for (index, item) in cards.iter().enumerate().skip(first).take(shown_rows) {
        tray = tray.child(queue_row(state, &cards, (index, item), tray_w));
    }
    if shown_rows > 0 && total > shown_rows {
        tray = tray.child(
            row()
                .size(Size::Fixed(tray_w), Size::Fixed(MORE_H))
                .padding(edges(SPACE_MD, 0.0, 0.0, 0.0))
                .align(Align::Center)
                .child(more_button(state, trays, total)),
        );
    }
    row()
        .key("chat.queue_slot")
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, 0.0, 0.0, GAP_BELOW))
        .align(Align::Start)
        .justify(Justify::Center)
        .child(tray)
}

/// The tray's title, which folds the rows away when there is room for them.
fn queue_header(state: &State, trays: &Trays, total: usize, tray_w: f32) -> El {
    let folded = state.is_detail_expanded(FOLD_KEY);
    // With no room for a row the header only counts: there is nothing to fold or open.
    let cramped = !folded && trays.queue_fit == 0;
    let header_label = if folded || cramped {
        tr_args("chat.queue.count", &[("n", Arg::Usize(total))])
    } else {
        tr("chat.queue.title")
    };
    let hovered_header = is_hovered(state, "queue.fold");
    let mut header = row()
        .size(Size::Fixed(tray_w), Size::Fixed(HEADER_H))
        .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
        .align(Align::Center);
    header = if cramped {
        // Where the button's label would sit.
        header.padding(edges(SPACE_XL, 0.0, SPACE_SM, 0.0)).child(
            El::text(header_label.clone(), FS_SMALL, fg_text())
                .medium()
                .size(
                    Size::Fixed(text_width_px(&header_label, FS_SMALL, true).ceil() + 1.0),
                    Size::Fixed(16.0),
                ),
        )
    } else {
        header.child(
            crate::view::widgets::press::Pressable::new("queue.fold", tr("chat.queue.fold"))
                .rest(if hovered_header {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(!folded)
                        .size(
                            Size::Fixed(
                                (text_width_px(&header_label, FS_SMALL, true) + 8.0 + 12.0 + 12.0)
                                    .ceil(),
                            ),
                            Size::Fixed(24.0),
                        )
                        .radius(RADIUS_SM)
                        .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
                        .gap(SPACE_MD)
                        .align(Align::Center)
                        .child(
                            El::text(
                                header_label.clone(),
                                FS_SMALL,
                                if hovered_header {
                                    t().accent_foreground
                                } else {
                                    fg_text()
                                },
                            )
                            .medium()
                            .size(
                                Size::Fixed(
                                    text_width_px(&header_label, FS_SMALL, true).ceil() + 1.0,
                                ),
                                Size::Fixed(16.0),
                            ),
                        )
                        .child(
                            El::icon(icons::svg(AppIcon::ChevronDown), ICON_SM, muted())
                                .key("chat.queue.chev")
                                .rotate_eased(if folded { 0.0 } else { std::f32::consts::PI }),
                        ),
                    |s: &mut State| s.toggle_details(FOLD_KEY.to_owned()),
                ),
        )
    };
    header
}

/// One queued message with its edit, order, remove and send buttons.
fn queue_row(
    state: &State,
    cards: &[crate::state::QueuedCard],
    (index, item): (usize, &crate::state::QueuedCard),
    tray_w: f32,
) -> El {
    let total = cards.len();
    // A narrow tray keeps only the icon; the button's name still says what it does.
    let icon_only = tray_w < 420.0;
    let hovered = row_hovered(state, index);
    // Sending now stops only the row's own chat.
    let busy = item.interrupts;
    let steer_label = if busy {
        tr("chat_agents.queue.interrupt")
    } else {
        tr("chat_agents.queue.send")
    };
    let send_hint = if busy {
        tr("chat_agents.queue.interrupt_hint")
    } else {
        tr("chat_agents.queue.send_hint")
    };
    let steer_w = if icon_only {
        24.0
    } else {
        (text_width_px(&steer_label, FS_SMALL, true) + 12.0 + 4.0 + 12.0 + 4.0).ceil()
    };
    let tools_w = if total > 1 { 98.0 } else { 50.0 };
    let tool_alpha: u8 = if hovered { 255 } else { 0 };
    let text_w = (tray_w - 18.0 - 16.0 - 32.0 - steer_w - tools_w).max(40.0);
    // Which chat (or terminal agent) gets it, when that is not obvious.
    let mut label = item.chat.clone().unwrap_or_default();
    if !label.is_empty() {
        label.push_str(" · ");
    }
    label.push_str(&item.preview);
    if item.extra_lines > 0 {
        label.push_str("  ");
        label.push_str(&tr_args(
            "a11y_i18n.plural.chat.queue.more_lines",
            &[("n", Arg::Usize(item.extra_lines))],
        ));
    }
    let shown = fit_text(&label, FS_BODY, text_w, false);
    // The reason keeps its own room: a long prompt must not push it out of sight.
    let waiting = item
        .waiting
        .as_deref()
        .map(|reason| fit_text(reason, FS_SMALL, (text_w * 0.4).max(40.0), false));
    let waiting_w = waiting.as_ref().map_or(0.0, |reason| {
        text_width_px(reason, FS_SMALL, false).ceil() + 1.0
    });
    let preview_w = if waiting.is_some() {
        (text_w - waiting_w - 8.0).max(24.0)
    } else {
        text_w
    };
    let shown = if waiting.is_some() {
        fit_text(&shown, FS_BODY, preview_w, false)
    } else {
        shown
    };
    let mut line = row()
        .key(format!("queue.row.{index}"))
        .enter(enter::list_insert(&row_identity(cards, index)))
        .size(Size::Fixed(tray_w), Size::Fixed(ROW_H))
        .padding(edges(SPACE_XL, 0.0, SPACE_SM, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .role("listitem")
        .label(tr_args(
            "chat.queue.row_aria",
            &[
                ("n", Arg::Usize(index + 1)),
                ("total", Arg::Usize(total)),
                ("text", Arg::Str(&item.preview)),
            ],
        ))
        .child(El::icon(icons::svg(AppIcon::ListEnd), ICON_LG, muted()))
        .child(
            El::text(shown, FS_BODY, t().chat_foreground_strong)
                .size(Size::Fixed(preview_w), Size::Fixed(20.0)),
        )
        .then_if(waiting.is_some(), |line| {
            line.child(
                El::text(waiting.clone().unwrap_or_default(), FS_SMALL, muted())
                    .size(Size::Fixed(waiting_w), Size::Fixed(16.0)),
            )
        })
        .child(spacer());
    line = line.child(row_actions(state, index, total, (tools_w, tool_alpha)));
    let steer_key = format!("queue.send.{index}");
    let steer_ink = if is_hovered(state, &steer_key) {
        t().accent_foreground
    } else {
        muted()
    };
    // The steer arrow: a square beside the text read as a checkbox.
    let action_icon = if busy {
        icons::svg(AppIcon::CornerDownRight)
    } else {
        SEND_SVG
    };
    let steer_spec = ButtonSpec::new(&steer_key, if icon_only { "" } else { &steer_label })
        .name(&send_hint)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm24)
        .width(steer_w)
        .radius(RADIUS_SM)
        .svg(action_icon)
        .icon_size(ICON_SM)
        .ink(steer_ink)
        .fill(if is_hovered(state, &steer_key) {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        });
    line = line.child(
        Button::new(steer_spec)
            .on_press(move |s: &mut State| {
                s.send_queued_now(index);
            })
            .build(state),
    );
    line
}

/// The edit, order and remove buttons of one row, faded in on hover.
fn row_actions(state: &State, index: usize, total: usize, (tools_w, tool_alpha): (f32, u8)) -> El {
    let dimmed = |c: Color| {
        crate::view::theme::wash(
            c,
            (f32::from(c.a) * (f32::from(tool_alpha) / 255.0)).round() as u8,
        )
    };
    let mut actions = row()
        .size(Size::Fixed(tools_w), Size::Fixed(24.0))
        .gap(0.0)
        .align(Align::Center)
        .child(
            icon_button(
                state,
                AppIcon::Pencil,
                &format!("queue.edit.{index}"),
                &tr("chat.queue.edit"),
                ICON_SM,
                dimmed(muted()),
            )
            .on_press(move |s: &mut State| {
                if s.edit_queued(index) {
                    s.focus_composer();
                }
            }),
        );
    if total > 1 {
        actions = actions
            .child(
                icon_button(
                    state,
                    AppIcon::ArrowUp,
                    &format!("queue.up.{index}"),
                    &tr("chat.queue.up"),
                    ICON_SM,
                    dimmed(if index == 0 { dim() } else { muted() }),
                )
                .on_press(move |s: &mut State| {
                    s.move_queued(index, true);
                }),
            )
            .child(
                icon_button(
                    state,
                    AppIcon::ArrowDown,
                    &format!("queue.down.{index}"),
                    &tr("chat.queue.down"),
                    ICON_SM,
                    dimmed(if index + 1 == total { dim() } else { muted() }),
                )
                .on_press(move |s: &mut State| {
                    s.move_queued(index, false);
                }),
            );
    }
    actions = actions.child(
        icon_button(
            state,
            AppIcon::Trash,
            &format!("queue.remove.{index}"),
            &tr("chat.queue.remove"),
            ICON_SM,
            dimmed(muted()),
        )
        .on_press(move |s: &mut State| {
            s.remove_queued(index);
        }),
    );
    actions
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_rows_motion_identity_follows_its_prompt_not_its_position() {
        let card = |text: &str| crate::state::QueuedCard {
            preview: text.to_owned(),
            extra_lines: 0,
            full: text.to_owned(),
            chat: None,
            interrupts: false,
            waiting: None,
        };
        let before = [card("a"), card("b"), card("b")];
        let after = [card("b"), card("b")];
        assert_eq!(row_identity(&before, 1), row_identity(&after, 0));
        assert_ne!(row_identity(&before, 1), row_identity(&before, 2));
    }

    use super::*;

    #[test]
    fn the_running_step_names_no_internal_tool() {
        assert_eq!(
            plain_step("run_command", "run_command cargo test"),
            ("Running tests".to_owned(), "cargo test".to_owned())
        );
        assert_eq!(
            plain_step("run_command", "run_command ls -la").0,
            "Running a command"
        );
        for (name, detail) in [
            ("read_file", "read_file src/retry.rs"),
            ("search_files", "search_files reset_delay"),
            ("edit", "edit src/retry.rs"),
            ("mcp__files__stat", "mcp__files__stat {}"),
        ] {
            let (words, target) = plain_step(name, detail);
            let text = format!("{words} {target}");
            assert!(!text.contains(name), "{name}: {text}");
        }
    }
}
