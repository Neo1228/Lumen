//! Todo list panel above the chat composer: the workspace plan the model keeps current through
//! the `todo` tool.

use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{FS_CAPTION, FS_SMALL, accent, dim, edges, muted};

use lumen_provider::todo::TodoStatus;

/// Height of one todo row.
const ROW_H: f32 = 22.0;
/// Header line height.
const HEADER_H: f32 = 24.0;
/// Most rows drawn before the overflow line takes over.
const MAX_ROWS: usize = 6;
/// Vertical padding of the panel card.
const PAD_Y: f32 = 8.0;

/// Height the todo panel occupies in the chat flow (0 when the list is empty).
pub(in crate::view) fn todo_panel_height(state: &State) -> f32 {
    let count = state.todos().len();
    if count == 0 {
        return 0.0;
    }
    let rows = count.min(MAX_ROWS) as f32;
    let overflow = if count > MAX_ROWS { 18.0 } else { 0.0 };
    PAD_Y * 2.0 + HEADER_H + rows * ROW_H + overflow + 8.0
}

/// The panel card, or a zero-height spacer when there are no todos.
pub(in crate::view) fn todo_panel(state: &State, chat_w: f32) -> El {
    let todos = state.todos();
    if todos.is_empty() {
        return row().size(Size::Grow(1.0), Size::Fixed(0.0));
    }
    let height = todo_panel_height(state);
    let done = todos
        .iter()
        .filter(|item| item.status == TodoStatus::Completed)
        .count();
    let card_w = chat_w.max(120.0);
    let inner_w = (card_w - 24.0).max(60.0);
    let mut card = col()
        .key("chat.todos")
        .role("group")
        .label(tr("todo.list"))
        .size(Size::Fixed(card_w), Size::Fixed(height - 8.0))
        .fill(t().chat_composer_surface)
        .border(t().chat_composer_border, 1.0)
        .radius(12.0)
        .padding(edges(12.0, PAD_Y, 12.0, PAD_Y))
        .gap(0.0);
    let header = tr_args(
        "todo.header",
        &[
            ("done", Arg::Usize(done)),
            ("total", Arg::Usize(todos.len())),
        ],
    );
    card = card.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(HEADER_H))
            .gap(6.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(AppIcon::ListChecks), 13.0, muted()))
            .child(El::text(
                fit_text(&header, FS_CAPTION, inner_w - 22.0, false),
                FS_CAPTION,
                muted(),
            )),
    );
    for item in todos.iter().take(MAX_ROWS) {
        let (glyph, color) = match item.status {
            TodoStatus::Completed => (AppIcon::Check, accent()),
            TodoStatus::InProgress => (AppIcon::CircleDot, t().callout_note),
            TodoStatus::Pending => (AppIcon::CircleDot, dim()),
        };
        let text_color = if item.status == TodoStatus::Completed {
            muted()
        } else {
            t().chat_foreground_strong
        };
        let fitted = fit_text(&item.content, FS_SMALL, inner_w - 24.0, false);
        card = card.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .gap(6.0)
                .align(Align::Center)
                .role("listitem")
                .label(tr_args(
                    "todo.row_aria",
                    &[
                        ("status", Arg::Str(&status_word(item.status))),
                        ("text", Arg::Str(&item.content)),
                    ],
                ))
                .child(El::icon(icons::svg(glyph), 12.0, color))
                .child(
                    El::text(fitted, FS_SMALL, text_color)
                        .size(Size::Fixed(inner_w - 24.0), Size::Fixed(16.0)),
                ),
        );
    }
    if todos.len() > MAX_ROWS {
        let more = tr_args("todo.more", &[("n", Arg::Usize(todos.len() - MAX_ROWS))]);
        card = card.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(18.0))
                .align(Align::Center)
                .child(El::text(more, FS_CAPTION, dim())),
        );
    }
    row()
        .key("chat.todo_slot")
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, 0.0, 0.0, 8.0))
        .align(Align::Start)
        .justify(Justify::Center)
        .child(card)
}

fn status_word(status: TodoStatus) -> String {
    match status {
        TodoStatus::Pending => tr("todo.pending"),
        TodoStatus::InProgress => tr("todo.in_progress"),
        TodoStatus::Completed => tr("todo.completed"),
    }
}
