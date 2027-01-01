//! The filter row of the workspace list.

use super::*;
use crate::theme_tokens::{SPACE_MD, SPACE_XS};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_TINT, CONTROL_INNER, FS_CAPTION, LINE_H_SMALL, RADIUS_SM, fg_text, muted,
};

/// Active / Sleeping / Archived chips with the counts the other views hold.
pub(super) fn filter_row(state: &State, section: &WorkspaceSection) -> El {
    let view = &section.view;
    let chips = [
        (
            ViewFilter::Active,
            tr("shell.workspaces.filter_active"),
            "workspaces.view.active",
            tr("shell.workspaces.show_active"),
            0usize,
        ),
        (
            ViewFilter::Sleeping,
            tr("shell.workspaces.filter_sleeping"),
            "workspaces.view.sleeping",
            tr("shell.workspaces.show_sleeping"),
            view.sleeping,
        ),
        (
            ViewFilter::Archived,
            tr("shell.workspaces.filter_archived"),
            "workspaces.view.archived",
            tr("shell.workspaces.show_archived"),
            view.archived,
        ),
    ];
    let mut line = row()
        .key("workspaces.filters")
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center);
    for (filter, name, key, aria, count) in chips {
        let text = if count > 0 {
            format!("{name} {count}")
        } else {
            name
        };
        let selected = view.view == filter;
        let hovered = is_hovered(state, key);
        let text_w = text_width_px(&text, FS_CAPTION, false).ceil();
        line = line.child(
            crate::view::widgets::press::Pressable::new(key, &aria)
                .rest(if selected {
                    fg_u8(ALPHA_TINT)
                } else if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(selected)
                        .size(Size::Fixed(text_w + 12.0), Size::Fixed(CONTROL_INNER))
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(text, FS_CAPTION, if selected { fg_text() } else { muted() })
                                .size(Size::Fixed(text_w + 1.0), Size::Fixed(LINE_H_SMALL)),
                        ),
                    move |s: &mut State| s.set_workspace_view(filter),
                ),
        );
    }
    line
}
