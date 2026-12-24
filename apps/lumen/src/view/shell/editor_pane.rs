//! A pane showing an editor tab: the file header, then the viewer or editor body the inspector
//! used to host, sized to the pane, then the facts footer while reading. A second file pane,
//! whose buffer is not the live one, shows its text and takes over when pressed.

use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::inspector::viewer_header::{
    CENTRE_FOOTER_H, CENTRE_HEADER_H, centre_viewer_footer, centre_viewer_header,
};
use crate::view::prelude::*;
use crate::view::text::{file_lang, mono_width};
use crate::view::theme::{FS_CAPTION, FS_LABEL, canvas, fg_text, muted};

/// The diff or conflict view of the Source Control tab, drawn in the centre pane.
pub(in crate::view) fn diff_pane(state: &State, width: f32, height: f32) -> El {
    crate::view::inspector::source_control::centre_diff(state, width, height)
}

pub(in crate::view) fn editor_pane(state: &State, width: f32, height: f32) -> El {
    let mut pane = col()
        .key("editor.pane")
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(canvas())
        .clip();
    // A restored tab shows an empty pane until its file has been read.
    if state.inspector().viewer.is_none() {
        return pane;
    }
    // Editing has its own footer inside the body; reading gets the facts footer.
    let footer_h = if state.inspector().edit_mode {
        0.0
    } else {
        CENTRE_FOOTER_H
    };
    pane = pane
        .child(centre_viewer_header(state, width))
        .child(inspector_viewer_body(
            state,
            width,
            (height - CENTRE_HEADER_H - footer_h).max(80.0),
        ));
    if footer_h > 0.0 {
        pane = pane.child(centre_viewer_footer(state, width));
    }
    pane
}
