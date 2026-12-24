//! Notes panel of the inspector and the split editor + live Markdown preview of an open note.

use crate::icons::{self, AppIcon};
use crate::state::NoteEntry;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::inspector::viewer::viewer_code_body;
use crate::view::inspector::viewer_markdown::viewer_markdown_preview;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::ICON_SM;
use crate::view::theme::{
    ALPHA_ROW_HOVER, FS_LABEL, FS_SMALL, RADIUS_SM, divider, edges, fg_text, muted,
};
use crate::view::widgets::{
    ScrollThumb, fixed_label, is_hovered, scroll_thumb, small_button, small_button_with_icon,
    spacer, thumb_len,
};

const ROW_H: f32 = 26.0;
const TOOLBAR_H: f32 = 34.0;

/// The inspector's Notes tab: new-note and split controls over the note list.
pub(in crate::view) fn inspector_notes_body(state: &State, width: f32, height: f32) -> El {
    let notes = state.notes();
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(8.0, 0.0, 8.0, 8.0));
    let split_label = if state.notes_split() {
        tr("inspector.notes.split_on")
    } else {
        tr("inspector.notes.split_off")
    };
    let toolbar_w = (width - 16.0).max(120.0);
    // Buttons as wide as their content, so the toolbar keeps the panel's side inset.
    let new_label = tr("inspector.notes.new");
    let new_w = crate::view::text::text_width_px(&new_label, FS_SMALL, false) + ICON_SM + 18.0;
    let split_w = crate::view::text::text_width_px(&split_label, FS_SMALL, true) + 10.0;
    body = body.child(
        row()
            .size(Size::Grow(1.0), Size::Fixed(TOOLBAR_H))
            .padding(edges(0.0, 2.0, 0.0, 2.0))
            .align(Align::Center)
            .child(
                small_button_with_icon(state, &new_label, AppIcon::Plus, "notes.new", new_w)
                    .on_press(|s: &mut State| {
                        s.new_note();
                    }),
            )
            .child(spacer())
            .child(
                small_button(state, &split_label, "notes.split", split_w)
                    .label(if state.notes_split() {
                        tr("inspector.notes.split_off_aria")
                    } else {
                        tr("inspector.notes.split_on_aria")
                    })
                    .on_press(|s: &mut State| s.toggle_notes_split()),
            ),
    );
    let view_h = (height - TOOLBAR_H - 8.0).max(40.0);
    let visible = ((view_h / ROW_H).floor() as usize).max(1);
    if notes.is_empty() {
        body = body.child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(72.0))
                .padding(Edges::xy(8.0, 8.0))
                .gap(4.0)
                .align(Align::Center)
                .child(
                    El::text(tr("inspector.notes.empty"), FS_LABEL, muted())
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                )
                .child(
                    El::text(
                        fit_text(
                            &tr("inspector.notes.hint"),
                            FS_SMALL,
                            toolbar_w - 16.0,
                            false,
                        ),
                        FS_SMALL,
                        muted(),
                    )
                    .fit_content()
                    .height(Size::Fixed(16.0)),
                ),
        );
        return body;
    }
    let start = state
        .scroll()
        .files_scroll
        .min(notes.len().saturating_sub(visible));
    for note in notes.iter().skip(start).take(visible) {
        body = body.child(note_row(state, note, toolbar_w));
    }
    if notes.len() > visible {
        let track_h = view_h.max(1.0);
        let thumb_h = thumb_len(track_h, visible as f32, notes.len() as f32);
        let travel = (notes.len() - visible) as f32;
        let thumb_y = (track_h - thumb_h) * (start as f32 / travel);
        body = body.child(scroll_thumb(
            ScrollThumb::Radix,
            width - 12.0,
            TOOLBAR_H + 8.0,
            track_h,
            thumb_h,
            thumb_y,
        ));
    }
    body
}

fn note_row(state: &State, note: &NoteEntry, width: f32) -> El {
    let key = format!("notes.row.{}", note.file);
    let hovered = is_hovered(state, &key);
    let selected = state
        .inspector()
        .viewer
        .is_some_and(|viewer| viewer.path == note.path);
    let fill = if selected {
        t().explorer_selected
    } else if hovered {
        fg_u8(ALPHA_ROW_HOVER)
    } else {
        Color::TRANSPARENT
    };
    let title = fit_text(&note.title, FS_SMALL, (width - 42.0).max(40.0), true);
    let file = note.file.clone();
    crate::view::widgets::press::Pressable::new(key, note.title.clone())
        .rest(fill)
        .build(
            row()
                .checked(selected)
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .radius(RADIUS_SM)
                .padding(edges(8.0, 2.0, 8.0, 2.0))
                .gap(4.0)
                .align(Align::Center)
                .child(El::icon(
                    icons::svg(AppIcon::FileText),
                    ICON_SM,
                    if selected { fg_text() } else { muted() },
                ))
                .child(fixed_label(&title, FS_SMALL, fg_text(), 16.0)),
            move |s: &mut State| {
                s.open_note(&file);
            },
        )
}

/// The open note split in two: the editor (or source view) on the left and its live Markdown
/// preview on the right. The preview reads the viewer rows the editor keeps in sync on each edit.
pub(in crate::view) fn notes_split_body(state: &State, width: f32, body_h: f32) -> El {
    let Some(viewer) = state.inspector().viewer else {
        return col().size(Size::Grow(1.0), Size::Fixed(body_h));
    };
    let split_w = ((width - 1.0) / 2.0).floor().max(120.0);
    let preview_w = (width - split_w - 1.0).max(120.0);
    row()
        .size(Size::Fixed(width), Size::Fixed(body_h))
        .clip()
        .child(viewer_code_body(state, split_w, body_h))
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(body_h))
                .fill(divider()),
        )
        .child(viewer_markdown_preview(
            state,
            &viewer.lines,
            preview_w,
            body_h,
        ))
}
