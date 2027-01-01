//! The General pane's sub-pages (`Workspace folder`, `Worktrees from other tools`, `Open in`):
//! the page title and the rows of each page.

mod folders;
mod open_in;
mod worktrees;

use folders::folder_rows;
use open_in::open_in_rows;
use worktrees::worktree_rows;

use crate::state::SettingsSub;
use crate::view::prelude::*;
use crate::view::settings::i18n::tr;
use crate::view::settings::metrics::{
    DESC_FS_PX, DESC_LINE_H_PX, PAGE_TITLE_H_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::rows::SettingsCols;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::CONTROL;
use crate::view::theme::{FS_SMALL, fg_text, muted};
use crate::view::theme::{ICON_MD, RADIUS_MD, SPACE_MD};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered, spacer,
};
use crate::view::theme::{CONTROL_LARGE};
use crate::view::theme::{HAIRLINE};
use crate::view::theme::FS_DISPLAY;

/// Height of the sub-page title row.
const TITLE_ROW_H: f32 = CONTROL_LARGE;

/// Input of a sub-page row.
pub(super) const INPUT_H: f32 = CONTROL_LARGE;

/// Height of an outline button and of a list row's ghost button.
pub(super) const BUTTON_H: f32 = CONTROL_LARGE;

pub(super) const ICON_BUTTON: f32 = CONTROL;

/// Padding above and below a pane row.
pub(super) const PAD_Y: f32 = SPACE_MD + HAIRLINE;

/// The title row of a sub-page. The header's parent crumb leads back.
pub(super) fn sub_title(kp: &str, sub: SettingsSub) -> El {
    let title = tr(sub.title());
    row()
        .size(Size::Grow(1.0), Size::Fixed(TITLE_ROW_H))
        .align(Align::Center)
        .child(
            row()
                .key(format!("{kp}settings.title"))
                .heading(1)
                .label(title.clone())
                .size(Size::Grow(1.0), Size::Fixed(PAGE_TITLE_H_PX))
                .align(Align::Center)
                .child(fixed_label_semibold(
                    &title,
                    FS_DISPLAY,
                    fg_text(),
                    PAGE_TITLE_H_PX,
                )),
        )
}

/// The rows of `sub`, grouped by markers (an untitled marker draws a card with no heading).
pub(in crate::view) fn sub_rows(
    state: &State,
    sub: SettingsSub,
    cols: SettingsCols,
    kp: &str,
) -> Vec<El> {
    match sub {
        SettingsSub::WorkspaceFolder => folder_rows(state, cols, kp),
        SettingsSub::Worktrees => worktree_rows(state, cols, kp),
        SettingsSub::OpenIn => open_in_rows(state, cols, kp),
    }
}

pub(super) fn hint_lines(text: &str, width: f32) -> Vec<String> {
    wrap_to_width(text, DESC_FS_PX, width, false)
}

pub(super) fn hint_block(lines: &[String], color: Color, width: f32) -> El {
    let mut block = col().size(
        Size::Fixed(width),
        Size::Fixed(lines.len() as f32 * DESC_LINE_H_PX),
    );
    for line in lines {
        block = block.child(El::text(line.clone(), DESC_FS_PX, color).size(
            Size::Fixed(text_width_px(line, DESC_FS_PX, false) + 1.0),
            Size::Fixed(DESC_LINE_H_PX),
        ));
    }
    block
}

pub(super) fn hint_lines_for_error(text: &str, width: f32) -> Vec<String> {
    hint_lines(&tr(text), width)
}

/// One entry of the sources box: title over subtitle on the left, `trailing` on the right.
pub(super) fn source_row(
    title: &str,
    subtitle: &str,
    mono: bool,
    width: f32,
    trailing: Vec<El>,
) -> El {
    let mut controls = row().align(Align::Center).gap(SPACE_MD);
    let mut controls_w = 8.0 * trailing.len().saturating_sub(1) as f32;
    for control in &trailing {
        if let Size::Fixed(w) = control.style.width {
            controls_w += w;
        }
    }
    controls = controls.size(
        Size::Fixed(controls_w),
        Size::Fixed(TITLE_LINE_H_PX + DESC_LINE_H_PX),
    );
    for control in trailing {
        controls = controls.child(control);
    }
    let text_w = (width - controls_w - 16.0).max(60.0);
    let sub: El = if mono {
        El::mono(
            fit_text(subtitle, DESC_FS_PX, text_w, false),
            FS_SMALL,
            muted(),
        )
        .size(Size::Fixed(text_w), Size::Fixed(DESC_LINE_H_PX))
    } else {
        fixed_label(
            &fit_text(subtitle, DESC_FS_PX, text_w, false),
            DESC_FS_PX,
            muted(),
            DESC_LINE_H_PX,
        )
    };
    row()
        .size(
            Size::Fixed(width),
            Size::Fixed(PAD_Y * 2.0 + TITLE_LINE_H_PX + DESC_LINE_H_PX),
        )
        .padding(Edges::xy(SPACE_MD, PAD_Y))
        .align(Align::Center)
        .child(
            col()
                .size(
                    Size::Grow(1.0),
                    Size::Fixed(TITLE_LINE_H_PX + DESC_LINE_H_PX),
                )
                .child(fixed_label_medium(
                    &fit_text(title, TITLE_FS_PX, text_w, true),
                    TITLE_FS_PX,
                    fg_text(),
                    TITLE_LINE_H_PX,
                ))
                .child(sub),
        )
        .child(spacer())
        .child(controls)
}

pub(super) fn icon_only_button(
    state: &State,
    key: String,
    label: &str,
    svg: &'static str,
    danger: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(&key, label, svg)
            .size(ICON_BUTTON)
            .icon_size(ICON_MD)
            .ink(if hovered && danger {
                t().danger
            } else if hovered {
                fg_text()
            } else {
                muted()
            })
            .fill(if hovered {
                crate::view::widgets::ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD),
        on_press,
    )
}
