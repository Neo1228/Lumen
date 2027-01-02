//! The actions of one task.

use super::*;
use crate::view::theme::{
    ALPHA_FAINT, CONTROL, CONTROL_COMPACT, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_MD, SPACE_MD,
    SPACE_XS,
};

/// The row's More menu: open in browser, copy the link.
pub(super) fn row_menu(
    state: &State,
    index: usize,
    main_w: f32,
    list_top: f32,
    page_start: usize,
    key_prefix: &str,
) -> Option<El> {
    let tasks = state.forge_tasks();
    tasks.visible_tasks().get(index)?;
    let k = |name: &str| format!("{key_prefix}{name}");
    let scroll = tasks.scroll_offset();
    let local = index.saturating_sub(page_start);
    let row_top = list_top + local as f32 * ROW_H - scroll;
    let width = 188.0;
    type MenuItem = (String, String, fn(&mut State, usize));
    let items: [MenuItem; 2] = [
        (
            k("tasks.menu.browser"),
            tr("forge.tasks.open_browser"),
            |s, i| {
                s.open_task_in_browser(i);
                s.forge_tasks_close_menu();
            },
        ),
        (k("tasks.menu.copy"), tr("forge.tasks.copy_link"), |s, i| {
            s.copy_task_link(i);
            s.forge_tasks_close_menu();
        }),
    ];
    let panel_h = 16.0 + 28.0 * items.len() as f32;
    let mut panel = popover_surface(k("tasks.menu"))
        .role("menu")
        .label(tr("forge.tasks.more_actions"))
        .size(Size::Fixed(width), Size::Fixed(panel_h));
    for (key, label, press) in items {
        let hovered = is_hovered(state, &key);
        panel = panel.child(
            crate::view::widgets::press::Pressable::new(key, label.clone())
                .rest(if hovered {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL))
                        .radius(RADIUS_MD)
                        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                        .align(Align::Center)
                        .child(text_line(label, FS_SMALL, fg_text(), LINE_H_SMALL)),
                    move |s: &mut State| press(s, index),
                ),
        );
    }
    let x = (main_w - GUTTER - width).max(8.0);
    let y = (row_top + ROW_H - 12.0).max(list_top);
    let scrim = row()
        .key(k("tasks.menu.scrim"))
        .role("button")
        .label(tr("forge.tasks.more_actions"))
        .size(Size::Fixed(main_w), Size::Fixed(4000.0))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.forge_tasks_close_menu());
    Some(
        row()
            .size(Size::Fixed(main_w), Size::Fixed(4000.0))
            .absolute(0.0, 0.0)
            .layer(1)
            .child(scrim)
            .child(panel.absolute(x, y)),
    )
}

/// `Start ->` and the chevron that opens the row's More menu, right-aligned in the last column.
pub(super) fn start_buttons(state: &State, index: usize, task: &ForgeTask, key_prefix: &str) -> El {
    let start_key = format!("{key_prefix}tasks.start.{index}");
    let more_key = format!("{key_prefix}tasks.more.{index}");
    let label = tr("forge.tasks.start");
    let kind_word = match task.kind {
        TaskKind::PullRequest => tr("forge.tasks.kind.pr"),
        TaskKind::Issue => tr("forge.tasks.kind.issue"),
    };
    let label_w = text_width_px(&label, FS_SMALL, true).ceil() + 1.0;
    let start_hover = is_hovered(state, &start_key);
    let more_hover = is_hovered(state, &more_key);
    let border = over(t().border_raised, t().surface);
    let start_w = (label_w + 12.0 + 12.0 + 4.0).max(72.0);
    let group = row()
        .size(Size::Fixed(start_w + 24.0), Size::Fixed(CONTROL_COMPACT))
        .gap(0.0)
        .align(Align::Center)
        .child(
            crate::view::widgets::press::Pressable::new(
                start_key,
                tr_args(
                    "forge.tasks.start_aria",
                    &[
                        ("kind", Arg::Str(&kind_word)),
                        ("title", Arg::Str(&task.title)),
                    ],
                ),
            )
            .rest(if start_hover {
                fg_u8(ALPHA_FAINT)
            } else {
                fg_u8(ALPHA_ROW_HOVER)
            })
            .build(
                row()
                    .size(Size::Fixed(start_w), Size::Fixed(CONTROL_COMPACT))
                    .border(border, 1.0)
                    .radius_left(RADIUS_MD)
                    .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                    .gap(SPACE_XS)
                    .center()
                    .child(
                        El::text(label, FS_SMALL, fg_text())
                            .semibold()
                            .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(El::icon(ARROW_RIGHT, ICON_SM, fg_text())),
                move |s: &mut State| s.start_workspace_from_task(index),
            ),
        )
        .child(
            crate::view::widgets::press::Pressable::new(more_key, tr("forge.tasks.more_actions"))
                .rest(if more_hover {
                    fg_u8(ALPHA_FAINT)
                } else {
                    fg_u8(ALPHA_ROW_HOVER)
                })
                .build(
                    row()
                        .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                        .border(border, 1.0)
                        .radius_right(RADIUS_MD)
                        .center()
                        .child(El::icon(
                            icons::svg(AppIcon::ChevronDown),
                            ICON_SM,
                            fg_text(),
                        )),
                    move |s: &mut State| s.forge_tasks_toggle_menu(index),
                ),
        );
    row()
        .size(Size::Fixed(ACTIONS_W), Size::Fixed(CONTROL_COMPACT))
        .align(Align::Center)
        .child(spacer())
        .child(group)
}
