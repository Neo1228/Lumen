//! Paging and source failures under the table.

use super::*;
use crate::view::theme::SPACE_XS;
use crate::view::theme::{CONTROL, CONTROL_LARGE, ROW_DETAIL_H};
use crate::view::theme::FS_SMALL;
use crate::view::theme::LINE_H_SMALL;
use crate::view::theme::LINE_H_BODY;

/// The amber partial-failure row shown under the table header.
pub(super) fn failure_row(state: &State, main_w: f32, key_prefix: &str) -> Option<El> {
    let (failed, count) = state.forge_tasks().failure_summary()?;
    let text = tr_args(
        "a11y_i18n.plural.forge.tasks.projects_failed",
        &[("failed", Arg::Usize(failed)), ("count", Arg::Usize(count))],
    );
    let amber = yellow();
    Some(
        row()
            .key(format!("{key_prefix}tasks.error.projects"))
            .role("status")
            .label(text.clone())
            .size(Size::Fixed(main_w), Size::Fixed(CONTROL_LARGE))
            .fill(mix(amber, t().surface, 10.0))
            .border(mix(amber, t().surface, 28.0), 1.0)
            .padding(Edges::xy(GUTTER, 0.0))
            .align(Align::Center)
            .child(text_line(text, FS_SMALL, amber, LINE_H_BODY)),
    )
}

/// Pagination footer: Previous, page numbers, Next.
pub(super) fn pagination_bar(
    state: &State,
    pages: usize,
    current: usize,
    main_w: f32,
    key_prefix: &str,
) -> El {
    let k = |name: &str| format!("{key_prefix}{name}");
    let btn_w = 96.0;
    let num_w = 32.0;
    let mut bar = row()
        .key(k("tasks.pagination"))
        .role("navigation")
        .label(tr("forge.tasks.pagination_aria"))
        .size(Size::Fixed(main_w), Size::Fixed(ROW_DETAIL_H))
        .border(over(divider(), t().surface), 1.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(SPACE_XS);
    let prev_key = k("tasks.page.prev");
    let prev_hover = is_hovered(state, &prev_key);
    let prev_enabled = current > 0;
    let prev_color = if prev_enabled { fg_text() } else { dim() };
    bar = bar.child(
        crate::view::widgets::press::Pressable::new(prev_key, tr("forge.tasks.pagination_prev"))
            .rest(if prev_hover && prev_enabled {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(btn_w), Size::Fixed(CONTROL))
                    .radius(RADIUS_MD)
                    .center()
                    .gap(SPACE_XS)
                    .child(El::icon(CHEVRON_LEFT, ICON_MD, prev_color))
                    .child(text_line(
                        tr("forge.tasks.pagination_prev"),
                        FS_SMALL,
                        prev_color,
                        LINE_H_SMALL,
                    )),
                |s: &mut State| s.tasks_prev_page(),
            ),
    );
    let entries: Vec<Option<usize>> = if pages <= 7 {
        (0..pages).map(Some).collect()
    } else {
        let mut out: Vec<Option<usize>> = Vec::new();
        out.push(Some(0));
        let start = current.saturating_sub(1).max(1);
        let end = (current + 1).min(pages - 2);
        if start > 1 {
            out.push(None);
        }
        for page in start..=end {
            out.push(Some(page));
        }
        if end + 1 < pages - 1 {
            out.push(None);
        }
        out.push(Some(pages - 1));
        out
    };
    for (index, entry) in entries.into_iter().enumerate() {
        match entry {
            None => {
                bar = bar.child(
                    row()
                        .size(Size::Fixed(num_w), Size::Fixed(CONTROL))
                        .center()
                        .child(text_line("...", FS_SMALL, muted(), LINE_H_SMALL)),
                );
            }
            Some(page) => {
                let key = k(&format!("tasks.page.{page}"));
                let hovered = is_hovered(state, &key);
                let active = page == current;
                bar = bar.child(
                    crate::view::widgets::press::Pressable::new(
                        key,
                        tr_args(
                            "forge.tasks.pagination_page",
                            &[("page", Arg::Usize(page + 1))],
                        ),
                    )
                    .rest(if active {
                        fg_text()
                    } else if hovered {
                        ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(active)
                            .size(Size::Fixed(num_w), Size::Fixed(num_w))
                            .radius(RADIUS_MD)
                            .center()
                            .child(El::text(
                                (page + 1).to_string(),
                                FS_SMALL,
                                if active { t().surface } else { muted() },
                            )),
                        move |s: &mut State| s.tasks_goto_page(page),
                    ),
                );
                let _ = index;
            }
        }
    }
    let next_key = k("tasks.page.next");
    let next_hover = is_hovered(state, &next_key);
    let next_enabled = current + 1 < pages;
    let next_color = if next_enabled { fg_text() } else { dim() };
    bar.child(
        crate::view::widgets::press::Pressable::new(next_key, tr("forge.tasks.pagination_next"))
            .rest(if next_hover && next_enabled {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(btn_w), Size::Fixed(CONTROL))
                    .radius(RADIUS_MD)
                    .center()
                    .gap(SPACE_XS)
                    .child(text_line(
                        tr("forge.tasks.pagination_next"),
                        FS_SMALL,
                        next_color,
                        LINE_H_SMALL,
                    ))
                    .child(El::icon(CHEVRON_RIGHT, ICON_MD, next_color)),
                |s: &mut State| s.tasks_next_page(),
            ),
    )
}
