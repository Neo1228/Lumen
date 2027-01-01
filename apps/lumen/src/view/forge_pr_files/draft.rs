//! The review comment draft box.

use super::*;
use crate::view::theme::SPACE_MD;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL_LARGE};

/// The typed reply or comment box: hint line, text, send and cancel. `DRAFT_H` high.
pub(super) fn draft_box(state: &State, width: f32, key: &str, hint: &str) -> El {
    let text = state
        .forge_pr()
        .draft
        .as_ref()
        .map(|d| d.text.clone())
        .unwrap_or_default();
    let shown = if text.is_empty() {
        fit_text(hint, FS_SMALL, width - 24.0, false)
    } else {
        let tail: String = text
            .chars()
            .rev()
            .take(((width - 24.0) / 7.0) as usize)
            .collect();
        format!("{}▏", tail.chars().rev().collect::<String>())
    };
    let color = if text.is_empty() { muted() } else { fg_text() };
    row()
        .key(key.to_owned())
        .size(Size::Fixed(width), Size::Fixed(DRAFT_H))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            row()
                .size(Size::Fixed(width - 140.0), Size::Fixed(CONTROL_LARGE))
                .border(t().border_strong, 1.0)
                .radius(RADIUS_MD)
                .padding(Edges::xy(SPACE_MD, 0.0))
                .align(Align::Center)
                .child(
                    El::text(shown, FS_SMALL, color)
                        .size(Size::Fixed(width - 160.0), Size::Fixed(LINE_H_SMALL)),
                ),
        )
        .child(small_button(
            state,
            format!("{key}.send"),
            &tr("forge.pr.draft.send"),
            |s: &mut State| s.pr_submit_draft(),
        ))
        .child(small_button(
            state,
            format!("{key}.cancel"),
            &tr("forge.pr.draft.cancel"),
            |s: &mut State| s.pr_cancel_draft(),
        ))
}
