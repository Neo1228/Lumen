//! Todo list panel above the chat composer: the workspace plan the model keeps current through
//! the `todo` tool.

use crate::icons::{self, AppIcon};
use crate::state::State;
use crate::theme_tokens::{SPACE_MD, SPACE_SM, SPACE_XL};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::queue_panel::{Trays, first_page, page};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::RADIUS_CARD;
use crate::view::theme::{FS_CAPTION, FS_SMALL, edges, muted, red};
use crate::view::theme::{ICON_LG, ICON_MD, RADIUS_SM};
use crate::view::widgets::{ghost_hover_fill, is_hovered, spacer};
use lumen_i18n::Arg;

use lumen_provider::todo::TodoStatus;

/// Height of one todo row.
pub(in crate::view) const TODO_ROW_H: f32 = 22.0;
/// The closed card and the 8 px under it.
pub(in crate::view) const TODO_CLOSED_H: f32 = PAD_Y * 2.0 + HEADER_H + 8.0;
/// Page keys of a list too long for the window.
const PAGE_KEY: &str = "chat.todos.page.";

/// Whether the list is open.
pub(in crate::view) fn todo_expanded(state: &State) -> bool {
    state.is_detail_expanded(EXPANDED_KEY)
}
/// Header line height: a 16px line, 8px above and below.
const HEADER_H: f32 = 32.0;
/// Vertical padding of the panel card.
const PAD_Y: f32 = SPACE_MD;
/// Detail key that expands the list.
const EXPANDED_KEY: &str = "chat.todos.expanded";

fn lucide(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    )
}

/// `lucide` task status glyphs.
fn status_glyph(status: TodoStatus) -> &'static str {
    static CIRCLE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static DOT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static CHECK: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static MINUS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static X: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    match status {
        TodoStatus::Pending => CIRCLE
            .get_or_init(|| lucide(r#"<circle cx="12" cy="12" r="10"/>"#))
            .as_str(),
        TodoStatus::InProgress => DOT
            .get_or_init(|| {
                lucide(
                    r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="1" fill="currentColor"/>"#,
                )
            })
            .as_str(),
        TodoStatus::Completed => CHECK
            .get_or_init(|| {
                lucide(
                    r#"<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>"#,
                )
            })
            .as_str(),
        TodoStatus::Skipped => MINUS
            .get_or_init(|| lucide(r#"<circle cx="12" cy="12" r="10"/><path d="M8 12h8"/>"#))
            .as_str(),
        TodoStatus::Failed => X
            .get_or_init(|| {
                lucide(
                    r#"<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>"#,
                )
            })
            .as_str(),
    }
}

/// The panel card as tall as `trays` allows, or a zero-height spacer when there are no todos.
pub(in crate::view) fn todo_panel(state: &State, chat_w: f32, trays: &Trays) -> El {
    let todos = state.todos();
    if todos.is_empty() || trays.todo_h <= 0.0 {
        return row().size(Size::Grow(1.0), Size::Fixed(0.0));
    }
    let height = trays.todo_h;
    let done = todos
        .iter()
        .filter(|item| item.status == TodoStatus::Completed)
        .count();
    let expanded = state.is_detail_expanded(EXPANDED_KEY);
    let card_w = chat_w.max(120.0);
    let inner_w = (card_w - 24.0).max(60.0);
    let mut card = col()
        .key("chat.todos")
        .role("list")
        .label(tr("todo.list"))
        .size(Size::Fixed(card_w), Size::Fixed(height - 8.0))
        .fill(t().chat_composer_surface)
        .border(t().chat_composer_border, 1.0)
        .radius(RADIUS_CARD)
        .padding(edges(SPACE_XL, PAD_Y, SPACE_XL, PAD_Y))
        .gap(0.0);
    let progress = tr_args(
        "chat_agents.todo.progress",
        &[
            ("done", Arg::Usize(done)),
            ("total", Arg::Usize(todos.len())),
        ],
    );
    let title = tr("chat_agents.todo.title");
    let toggle_key = "chat.todos.toggle";
    let hovered = is_hovered(state, toggle_key);
    let progress_text = format!("{done}/{}", todos.len());
    let progress_w = text_width_px(&progress_text, FS_CAPTION, false).ceil() + 1.0;
    let header = crate::view::widgets::press::Pressable::new(toggle_key, progress)
        .rest(if hovered {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(expanded)
                .size(Size::Fixed(inner_w), Size::Fixed(HEADER_H))
                .gap(SPACE_SM)
                .padding(edges(0.0, 0.0, 0.0, 0.0))
                .radius(RADIUS_SM)
                .align(Align::Center)
                .child(El::icon(
                    icons::svg(AppIcon::ListChecks),
                    ICON_LG,
                    if hovered {
                        t().accent_foreground
                    } else {
                        muted()
                    },
                ))
                .child(
                    El::text(
                        title,
                        FS_CAPTION,
                        if hovered {
                            t().accent_foreground
                        } else {
                            muted()
                        },
                    )
                    .medium(),
                )
                .child(spacer())
                .child(
                    El::text(progress_text, FS_CAPTION, muted())
                        .size(Size::Fixed(progress_w), Size::Fixed(16.0)),
                )
                .child(
                    El::icon(icons::svg(AppIcon::ChevronRight), ICON_MD, muted()).rotate_eased(
                        if expanded {
                            std::f32::consts::FRAC_PI_2
                        } else {
                            0.0
                        },
                    ),
                ),
            |s: &mut State| s.toggle_details(EXPANDED_KEY.to_owned()),
        );
    card = card.child(header);
    if expanded && trays.todo_lines > 0 {
        // A list longer than the window shows one page and a line that leads on.
        let paged = trays.todo_lines < todos.len();
        let per_page = trays.todo_lines - usize::from(paged);
        let first = if paged {
            (page(state, PAGE_KEY) * per_page).min((todos.len() - 1) / per_page * per_page)
        } else {
            0
        };
        for item in todos.iter().skip(first).take(per_page) {
            let glyph = status_glyph(item.status);
            let (color, text_color, medium) = match item.status {
                TodoStatus::Completed | TodoStatus::Skipped => (muted(), muted(), false),
                TodoStatus::Failed => (red(), muted(), false),
                TodoStatus::InProgress => (muted(), t().chat_foreground_strong, true),
                TodoStatus::Pending => (muted(), t().chat_foreground_strong, false),
            };
            let fitted = fit_text(&item.content, FS_SMALL, inner_w - 20.0, medium);
            let mut label = El::text(fitted, FS_SMALL, text_color)
                .size(Size::Fixed(inner_w - 20.0), Size::Fixed(16.0));
            if medium {
                label = label.medium();
            }
            card = card.child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(TODO_ROW_H))
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .role("listitem")
                    .label(tr_args(
                        "todo.row_aria",
                        &[
                            ("status", Arg::Str(&status_word(item.status))),
                            ("text", Arg::Str(&item.content)),
                        ],
                    ))
                    .child(El::icon(glyph, ICON_MD, color))
                    .child(label),
            );
        }
        if paged {
            let next = first + per_page;
            let label = if next < todos.len() {
                tr_args("chat.queue.more", &[("n", Arg::Usize(todos.len() - next))])
            } else {
                tr("chat.queue.start")
            };
            let turn_page = page(state, PAGE_KEY) + 1;
            let width = (text_width_px(&label, FS_SMALL, false).ceil() + 1.0).min(inner_w);
            card = card.child(
                crate::view::widgets::press::Pressable::new("chat.todos.more", label.clone())
                    .rest(if is_hovered(state, "chat.todos.more") {
                        ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .size(Size::Fixed(width), Size::Fixed(TODO_ROW_H))
                            .radius(RADIUS_SM)
                            .align(Align::Center)
                            .child(
                                El::text(label, FS_SMALL, muted())
                                    .size(Size::Fixed(width), Size::Fixed(16.0)),
                            ),
                        move |s: &mut State| {
                            if next < todos_len(s) {
                                s.toggle_details(format!("{PAGE_KEY}{turn_page}"));
                            } else {
                                first_page(s, PAGE_KEY);
                            }
                        },
                    ),
            );
        }
    }
    row()
        .key("chat.todo_slot")
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(0.0, 0.0, 0.0, SPACE_MD))
        .align(Align::Start)
        .justify(Justify::Center)
        .child(card)
}

fn todos_len(state: &State) -> usize {
    state.todos().len()
}

fn status_word(status: TodoStatus) -> String {
    match status {
        TodoStatus::Pending => tr("todo.pending"),
        TodoStatus::InProgress => tr("todo.in_progress"),
        TodoStatus::Completed => tr("todo.completed"),
        TodoStatus::Skipped => tr("chat_agents.todo.skipped"),
        TodoStatus::Failed => tr("chat_agents.todo.failed"),
    }
}
