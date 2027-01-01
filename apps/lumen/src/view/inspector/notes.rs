//! Notes panel of the inspector and the split editor + live Markdown preview of an open note.

use crate::icons::{self, AppIcon};
use crate::state::NoteEntry;
use crate::view::i18n::tr;
use crate::view::inspector::viewer::viewer_code_body;
use crate::view::inspector::viewer_markdown::viewer_markdown_preview;
use crate::view::prelude::*;
use crate::view::theme::{FS_SMALL, ICON_SM, SPACE_2XS, SPACE_MD, divider, edges};
use crate::view::widgets::list_row::ListRow;
use crate::view::widgets::{
    ScrollThumb, inline_empty, scroll_thumb, small_button, small_button_with_icon, spacer,
    thumb_len,
};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE};

const ROW_H: f32 = CONTROL_COMPACT;
const TOOLBAR_H: f32 = CONTROL_LARGE;

/// The inspector's Notes tab: new-note and split controls over the note list.
pub(in crate::view) fn inspector_notes_body(state: &State, width: f32, height: f32) -> El {
    let notes = state.notes();
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, SPACE_MD));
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
            .padding(edges(0.0, SPACE_2XS, 0.0, SPACE_2XS))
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
        body = body.child(inline_empty(
            &tr("inspector.notes.empty"),
            &tr("inspector.notes.hint"),
            toolbar_w,
        ));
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
    let selected = state
        .inspector()
        .viewer
        .is_some_and(|viewer| viewer.path == note.path);
    let file = note.file.clone();
    // 10px of the row stays free for the scroll thumb's lane.
    ListRow::new(
        format!("notes.row.{}", note.file),
        &note.title,
        width - 10.0,
    )
    .icon(icons::svg(AppIcon::FileText))
    .height(ROW_H)
    .selected(selected)
    .build(state, move |s: &mut State| {
        s.open_note(&file);
    })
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
