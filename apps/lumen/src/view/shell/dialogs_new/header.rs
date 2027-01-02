//! The title row of the new workspace dialog.

use super::*;
use crate::view::theme::{CONTROL_COMPACT, FS_TITLE};

/// Height of the dialog title line.
pub(super) const TITLE_ROW_H: f32 = CONTROL_COMPACT;

pub(super) fn title_row(inner: f32) -> El {
    // The menu item, the sidebar button and the dialog all say "New workspace".
    let title = tr("newws.title");
    let title_w = text_width_px(&title, FS_TITLE, true) + 1.0;
    row()
        .size(Size::Fixed(inner), Size::Fixed(TITLE_ROW_H))
        .child(
            El::text(title, FS_TITLE, fg_text())
                .semibold()
                .key("frame.title")
                .size(Size::Fixed(title_w), Size::Fixed(TITLE_ROW_H)),
        )
}

/// The close button in the panel's top-right corner (`absolute top-4 right-4`).
pub(super) fn close_button(state: &State) -> El {
    crate::view::widgets::controls::dialog_close(
        state,
        "newws.close",
        &tr("overlay.action.close"),
        |s: &mut State| s.close_nav_overlay(),
    )
}
