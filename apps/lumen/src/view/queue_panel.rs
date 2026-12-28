//! Queued-prompt cards above the chat composer: every prompt waiting behind the running turn
//! gets a row with send-now, edit, move and remove actions.

use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::state::i18n::Arg;
use crate::view::chat::tools::{ToolPhase, tool_row_target, tool_row_verb};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, humanize_tool, text_width_px};
use crate::view::theme::{FS_BODY, FS_SMALL, dim, edges, fg_text, muted};
use crate::view::theme::{ICON_LG, ICON_SM, RADIUS_SM};
use crate::view::widgets::{ghost_hover_fill, icon_button, is_hovered, spacer};

/// Height of one queue row (`py-1` around a 13px line at 20px leading, plus the 8px row padding).
const ROW_H: f32 = 36.0;
/// Header line height (`h-8`).
const HEADER_H: f32 = 32.0;
/// Full row cap (`NativeChatQueuedMessageList`): up to six rows before "+N more".
const MAX_ROWS: usize = 6;
/// Height of the "+N more" button row.
const MORE_H: f32 = 28.0;
/// Width of one 12px icon button (`icon_button` adds 12px).
/// Gap under the tray.
const GAP_BELOW: f32 = 4.0;
/// Detail key that folds the list (the header chevron).
const FOLD_KEY: &str = "chat.queue.folded";
/// Detail key that lists every row instead of the first few.
const ALL_KEY: &str = "chat.queue.all";

/// lucide `send` (paper plane) for the send-now action while no turn runs.
const SEND_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z"/><path d="m21.854 2.147-10.94 10.939"/></svg>"#;

fn visible_rows(state: &State, count: usize) -> usize {
    if state.is_detail_expanded(FOLD_KEY) {
        0
    } else if state.is_detail_expanded(ALL_KEY) {
        count
    } else {
        count.min(MAX_ROWS)
    }
}

/// Height the queue tray occupies in the chat flow (0 when nothing is queued).
pub(in crate::view) fn queue_panel_height(state: &State) -> f32 {
    let count = state.chat_queued_count();
    if count == 0 {
        return 0.0;
    }
    let rows = visible_rows(state, count);
    let more = if rows > 0 && count > rows {
        MORE_H
    } else {
        0.0
    };
    HEADER_H + rows as f32 * ROW_H + more + GAP_BELOW
}

/// Height of the running-turn line.
const TURN_LINE_H: f32 = 24.0;

/// Below this window height a waiting card takes the running-turn line's room: the turn is
/// waiting for the answer anyway.
pub(in crate::view) const SHORT_WINDOW_H: f32 = 440.0;

/// Height the running-turn line takes above the composer (0 while no turn runs).
pub(in crate::view) fn turn_line_height(state: &State) -> f32 {
    let card_needs_it =
        state.panels().viewport.1 < SHORT_WINDOW_H && !state.visible_approvals().is_empty();
    if state.turn_activity().is_some() && !card_needs_it {
        TURN_LINE_H
    } else {
        0.0
    }
}

/// "Working 2m 10s · cargo test": how long the turn has run and its current step.
pub(in crate::view) fn turn_line(state: &State, chat_w: f32) -> El {
    let width = chat_w.max(160.0);
    let Some((secs, step)) = state.turn_activity() else {
        return row().size(Size::Grow(1.0), Size::Fixed(0.0));
    };
    let mut text = tr_args(
        "chat_agents.turn.working_for",
        &[(
            "duration",
            Arg::Str(&crate::view::text::format_duration(secs.max(1))),
        )],
    );
    if let Some((name, detail)) = step {
        text.push_str(" · ");
        text.push_str(&step_text(&name, &detail));
    }
    let shown = fit_text(&text, FS_SMALL, width - 16.0, false);
    row()
        .key("chat.turn.activity")
        .role("status")
        .label(text)
        .size(Size::Fixed(width), Size::Fixed(TURN_LINE_H))
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .align(Align::Center)
        .child(
            El::text(shown, FS_SMALL, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
}

/// The running call as its tool row words it: a command alone, else what is being done to what.
/// Internal tool names never show.
fn step_text(name: &str, detail: &str) -> String {
    let category = icons::tool_category(name);
    let target = tool_row_target(category, name, detail);
    if category == icons::ToolCategory::Command && !target.is_empty() {
        return target;
    }
    let verb = tool_row_verb(category, ToolPhase::Running).unwrap_or_else(|| {
        match name
            .strip_prefix("mcp__")
            .and_then(|rest| rest.split_once("__"))
        {
            Some((server, tool)) => [server, tool].join(" / "),
            None => humanize_tool(name),
        }
    });
    [verb, target].join(" ").trim_end().to_owned()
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

/// The queue tray, or a zero-height spacer when nothing is queued. It sits on the canvas with no
/// card: a fold header, one row per prompt with a Steer button (send now), tools on hover.
pub(in crate::view) fn queue_panel(state: &State, chat_w: f32) -> El {
    let cards = state.chat_queue_cards();
    if cards.is_empty() {
        return row().size(Size::Grow(1.0), Size::Fixed(0.0));
    }
    let height = queue_panel_height(state);
    let tray_w = chat_w.max(160.0);
    let total = cards.len();
    let folded = state.is_detail_expanded(FOLD_KEY);
    let shown_rows = visible_rows(state, total);
    let header_label = if folded {
        tr_args("chat.queue.count", &[("n", Arg::Usize(total))])
    } else {
        tr("chat.queue.title")
    };
    let hovered_header = is_hovered(state, "queue.fold");
    let header = row()
        .size(Size::Fixed(tray_w), Size::Fixed(HEADER_H))
        .padding(edges(6.0, 0.0, 6.0, 0.0))
        .align(Align::Center)
        .child(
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
                        .padding(edges(6.0, 0.0, 6.0, 0.0))
                        .gap(8.0)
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
        );
    let mut tray = col()
        .key("chat.queue")
        .role("list")
        .label(tr("chat.queue.list"))
        .size(Size::Fixed(tray_w), Size::Fixed(height - GAP_BELOW))
        .gap(0.0)
        .child(header);
    // A narrow tray keeps only the icon; the button's name still says what it does.
    let icon_only = tray_w < 420.0;
    for (index, item) in cards.iter().enumerate().take(shown_rows) {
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
            .size(Size::Fixed(tray_w), Size::Fixed(ROW_H))
            .padding(edges(12.0, 0.0, 6.0, 0.0))
            .gap(8.0)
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
                    12.0,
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
                        12.0,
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
                        12.0,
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
                14.0,
                dimmed(muted()),
            )
            .on_press(move |s: &mut State| {
                s.remove_queued(index);
            }),
        );
        line = line.child(actions);
        let steer_key = format!("queue.send.{index}");
        let steer_hover = is_hovered(state, &steer_key);
        // The steer arrow: a square beside the text read as a checkbox.
        let action_icon = if busy {
            icons::svg(AppIcon::CornerDownRight)
        } else {
            SEND_SVG
        };
        line = line.child(
            crate::view::widgets::press::Pressable::new(steer_key, send_hint.clone())
                .rest(if steer_hover {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(steer_w), Size::Fixed(24.0))
                        .radius(RADIUS_SM)
                        .padding(edges(4.0, 0.0, 4.0, 0.0))
                        .gap(4.0)
                        .align(Align::Center)
                        .child(El::icon(
                            action_icon,
                            ICON_SM,
                            if steer_hover {
                                t().accent_foreground
                            } else {
                                muted()
                            },
                        ))
                        .then_if(!icon_only, |el| {
                            el.child(
                                El::text(
                                    steer_label.clone(),
                                    FS_SMALL,
                                    if steer_hover {
                                        t().accent_foreground
                                    } else {
                                        muted()
                                    },
                                )
                                .medium()
                                .size(
                                    Size::Fixed(
                                        text_width_px(&steer_label, FS_SMALL, true).ceil() + 1.0,
                                    ),
                                    Size::Fixed(16.0),
                                ),
                            )
                        }),
                    move |s: &mut State| {
                        s.send_queued_now(index);
                    },
                ),
        );
        tray = tray.child(line);
    }
    if shown_rows > 0 && total > shown_rows {
        let more = tr_args("chat.queue.more", &[("n", Arg::Usize(total - shown_rows))]);
        let hover = is_hovered(state, "queue.more");
        let more_w = (text_width_px(&more, FS_SMALL, true) + 12.0).ceil();
        tray = tray.child(
            row()
                .size(Size::Fixed(tray_w), Size::Fixed(MORE_H))
                .padding(edges(8.0, 0.0, 0.0, 0.0))
                .align(Align::Center)
                .child(
                    crate::view::widgets::press::Pressable::new("queue.more", more.clone())
                        .rest(if hover {
                            ghost_hover_fill()
                        } else {
                            Color::TRANSPARENT
                        })
                        .build(
                            row()
                                .size(Size::Fixed(more_w), Size::Fixed(24.0))
                                .radius(RADIUS_SM)
                                .padding(edges(6.0, 0.0, 6.0, 0.0))
                                .align(Align::Center)
                                .child(
                                    El::text(
                                        more.clone(),
                                        FS_SMALL,
                                        if hover { fg_text() } else { muted() },
                                    )
                                    .medium()
                                    .size(
                                        Size::Fixed(
                                            text_width_px(&more, FS_SMALL, true).ceil() + 1.0,
                                        ),
                                        Size::Fixed(16.0),
                                    ),
                                ),
                            |s: &mut State| s.toggle_details(ALL_KEY.to_owned()),
                        ),
                ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_running_step_names_no_internal_tool() {
        assert_eq!(
            step_text("run_command", "run_command cargo test"),
            "cargo test"
        );
        for (name, detail) in [
            ("read_file", "read_file src/retry.rs"),
            ("search_files", "search_files reset_delay"),
            ("edit", "edit src/retry.rs"),
            ("mcp__files__stat", "mcp__files__stat {}"),
        ] {
            let text = step_text(name, detail);
            assert!(!text.contains(name), "{name}: {text}");
        }
    }
}
