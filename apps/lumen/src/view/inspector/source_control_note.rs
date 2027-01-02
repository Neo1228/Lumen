//! One review note in the shelf under the list of changes.

use super::fit_path::text_width;
use super::source_control::glyph_button;
use super::source_control_icons as glyphs;
use super::source_control_list::{NOTE_ROW_H, row_hovered};
use crate::theme_tokens::mix_alpha;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    FS_CAPTION, ICON_SM, LINE_H_SMALL, RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XL, edges, fg_text,
    muted,
};
use lumen_i18n::Arg;
use std::borrow::Cow;

/// The line, the file and the start of the note; hovering offers to delete it.
pub(super) fn note_row(state: &State, width: f32, note: &crate::state::ReviewNote) -> El {
    let key = format!("scm.note.{}", note.id);
    let hovered = row_hovered(state, &key);
    let base = note.path.rsplit('/').next().unwrap_or(&note.path);
    let chip = format!(
        "{}{}",
        if note.side == crate::state::NoteSide::Old {
            "−"
        } else {
            "L"
        },
        note.line
    );
    let chip_text_w = text_width(&chip, FS_CAPTION, false) + 1.0;
    let chip_w = chip_text_w + 9.0;
    let id = note.id;
    let sent_tag = tr("scm.sent_tag");
    let tag = if note.sent { sent_tag.as_str() } else { "" };
    let name = format!("{tag}{base} ·");
    let natural_w = text_width(&name, FS_CAPTION, false);
    let name_w = natural_w.min((width * 0.5).round());
    let shown_name = if natural_w <= name_w {
        name
    } else {
        fit_text(&name, FS_CAPTION, name_w, false)
    };
    // The dot has the same space after it as before it.
    let space = text_width("· ·", FS_CAPTION, false) - 2.0 * text_width("·", FS_CAPTION, false);
    let budget = (width - 16.0 - chip_w - 8.0 - 36.0 - name_w - space).max(40.0);
    let body = if note.body.contains('\n') {
        Cow::Owned(note.body.replace('\n', " "))
    } else {
        Cow::Borrowed(note.body.as_str())
    };
    let ink = if note.sent { muted() } else { fg_text() };
    let mut el = crate::view::widgets::press::Pressable::new(
        key.clone(),
        tr_args(
            "scm.note_aria",
            &[
                ("path", Arg::Str(&note.path)),
                ("line", Arg::I64(i64::from(note.line))),
            ],
        ),
    )
    .build(
        row()
            .size(Size::Fixed(width), Size::Fixed(NOTE_ROW_H))
            .padding(edges(SPACE_XL, 0.0, SPACE_MD, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(
                row()
                    .size(Size::Fixed(chip_w), Size::Fixed(LINE_H_SMALL))
                    .fill(mix_alpha(t().text_muted, 18.0, 255))
                    .radius(RADIUS_SM)
                    .center()
                    .child(
                        El::text(chip, FS_CAPTION, muted())
                            .size(Size::Fixed(chip_text_w), Size::Fixed(LINE_H_SMALL)),
                    ),
            )
            .child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
                    .gap(space)
                    .child(
                        El::text(shown_name, FS_CAPTION, ink)
                            .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::text(fit_text(&body, FS_CAPTION, budget, false), FS_CAPTION, ink)
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            ),
        move |s: &mut State| s.note_jump(id),
    );
    if hovered {
        el = el.fill(mix_alpha(t().selected, 40.0, 255)).child(
            glyph_button(
                state,
                &format!("{key}|note-delete"),
                glyphs::TRASH,
                &tr("scm.action.note_delete"),
                ICON_SM,
                muted(),
            )
            .on_press(move |s: &mut State| s.note_delete(id)),
        );
    }
    el
}
