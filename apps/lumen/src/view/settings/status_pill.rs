//! Saving feedback in the full-window Settings: the status line is hidden with the rest of the app
//! chrome, so the last message ("Saved", "Sound Ping", an error) shows as a pill over the page.

use crate::state::StatusKind;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::RADIUS_MD;
use crate::view::theme::{FS_BODY, SPACE_XL, SPACE_MD, fg_text, red};
use crate::view::widgets::fixed_label;
use crate::view::theme::{LINE_H_BODY, SPACE_2XL};
use crate::view::theme::{CONTROL_LARGE};

const PILL_H: f32 = CONTROL_LARGE;
const BOTTOM_GAP: f32 = SPACE_2XL;

/// The pill for the current status message, `None` while the line is idle.
pub(in crate::view) fn settings_status_pill(
    state: &State,
    width: f32,
    height: f32,
    top: f32,
) -> Option<El> {
    let kind = state.status_kind();
    if matches!(
        kind,
        StatusKind::Ready | StatusKind::Indexing | StatusKind::Working
    ) || state.status().is_empty()
        || state.status_expired()
    {
        return None;
    }
    let text = fit_text(
        state.status(),
        FS_BODY,
        (width - 96.0).clamp(120.0, 560.0),
        false,
    );
    let text_w = crate::view::text::text_width_px(&text, FS_BODY, false) + 1.0;
    let open = crate::view::settings::fields::open_pane_button(
        state,
        "settings.status.open_pane",
        state.status(),
        24.0,
    );
    let w = text_w + 32.0 + open.as_ref().map_or(0.0, |(_, button_w)| button_w + 8.0);
    let error = kind.is_error();
    let mut pill = row()
        .key("settings.status")
        .role("status")
        .label(state.status().to_owned())
        .size(Size::Fixed(w), Size::Fixed(PILL_H))
        .absolute(width - w - BOTTOM_GAP, top + height - PILL_H - BOTTOM_GAP)
        .fill(t().surface_raised)
        .border(if error { red() } else { t().border }, 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_XL, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(fixed_label(
            &text,
            FS_BODY,
            if error { red() } else { fg_text() },
            LINE_H_BODY,
        ));
    if let Some((button, _)) = open {
        pill = pill.child(button);
    }
    Some(pill.enter(crate::view::widgets::enter::popover(
        "settings.status",
        crate::view::widgets::enter::Side::Top,
    )))
}
