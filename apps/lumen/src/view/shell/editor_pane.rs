//! A pane showing an editor tab: the file header, then the viewer or editor body the inspector
//! used to host, sized to the pane, then the facts footer while reading. A second file pane,
//! whose buffer is not the live one, shows its text and takes over when pressed.

use crate::theme_tokens::{SPACE_MD};
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::inspector::viewer_header::{
    CENTRE_FOOTER_H, CENTRE_HEADER_H, centre_viewer_footer, centre_viewer_header,
};
use crate::view::inspector::viewer_markdown::set_preview_anchor;
use crate::view::prelude::*;
use crate::view::text::{file_lang, mono_width};
use crate::view::theme::{FS_SMALL, canvas, fg_text, muted};
use lumen_i18n::Arg;
use crate::view::theme::{FS_BODY, LINE_H_SMALL};
use crate::view::theme::{CONTROL};

/// The diff or conflict view of the Source Control tab, drawn in the centre pane.
pub(in crate::view) fn diff_pane(state: &State, width: f32, height: f32) -> El {
    crate::view::inspector::source_control::centre_diff(state, width, height)
}

/// The pane of `group` whose selected tab is the file `path`: the live editor when its buffer
/// is the foreground one, else its text.
pub(in crate::view) fn file_pane(
    state: &State,
    group: u32,
    path: &str,
    (width, height): (f32, f32),
    origin: (f32, f32),
) -> El {
    let live = state
        .inspector()
        .viewer
        .is_some_and(|viewer| viewer.path == path);
    match state.editor_peek(path) {
        Some(peek) if !live => peek_pane(state, group, path, &peek, width, height),
        _ if live => editor_pane(state, width, height, origin),
        // Still being read after a restore.
        _ => col()
            .size(Size::Fixed(width), Size::Fixed(height))
            .fill(canvas()),
    }
}

/// Unwrapped, highlighted rows of a buffer another pane holds the caret for.
fn peek_pane(
    state: &State,
    group: u32,
    path: &str,
    peek: &crate::state::PeekView<'_>,
    width: f32,
    height: f32,
) -> El {
    const HEAD_H: f32 = CONTROL;
    let row_h = state.editor_row_height();
    let body_h = (height - HEAD_H - 1.0).max(row_h);
    let first = (peek.scroll / row_h).floor().max(0.0) as usize;
    let shown = (body_h / row_h).ceil() as usize + 1;
    let lang = file_lang(path);
    let mut body = col().size(Size::Fixed(width), Size::Fixed(body_h)).clip();
    for (index, line) in peek.lines.iter().enumerate().skip(first).take(shown) {
        let y = index as f32 * row_h - peek.scroll;
        let mut text = row()
            .size(Size::Fixed(width), Size::Fixed(row_h))
            .absolute(0.0, y)
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(0.0)
            .child(
                El::mono(format!("{:>4}  ", index + 1), FS_SMALL, muted())
                    .size(Size::Fixed(44.0), Size::Fixed(row_h)),
            );
        for (chunk, color) in crate::view::chat::code::highlight_code_line(line, lang) {
            if chunk.is_empty() {
                continue;
            }
            let w = mono_width(&chunk, FS_BODY) + 0.35;
            text = text.child(
                El::mono(chunk, FS_BODY, color).size(Size::Fixed(w.max(1.0)), Size::Fixed(row_h)),
            );
        }
        body = body.child(text);
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let title = if peek.dirty {
        format!("{name} \u{2022}")
    } else {
        name.to_owned()
    };
    let head = row()
        .size(Size::Fixed(width), Size::Fixed(HEAD_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(
            El::text(title, FS_SMALL, fg_text())
                .fit_content()
                .height(Size::Fixed(16.0)),
        )
        .child(
            El::text(tr("sidebar_home.pane.press_to_edit"), FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    let key = format!("dock.{group}.peek");
    crate::view::widgets::press::Pressable::new(
        key.clone(),
        tr_args(
            "sidebar_home.pane.open_file_here",
            &[("name", Arg::Str(name))],
        ),
    )
    .frame(col().key(key))
    .size(Size::Fixed(width), Size::Fixed(height))
    .fill(canvas())
    .gap(0.0)
    .clip()
    .child(head)
    .child(crate::view::widgets::hairline(t().border, 1.0))
    .child(body)
    .on_press(move |s: &mut State| s.focus_pane(group))
}

fn editor_pane(state: &State, width: f32, height: f32, origin: (f32, f32)) -> El {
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
    // A PDF has its own bar under the pages, so it gets no second footer.
    let footer_h = if state.inspector().edit_mode || state.viewer_pdf_active() {
        0.0
    } else {
        CENTRE_FOOTER_H
    };
    // The rendered Markdown preview, the last thing above the footer, records its text lines
    // for selection from here.
    set_preview_anchor(Some((origin.0, origin.1 + height - footer_h)));
    let body = inspector_viewer_body(
        state,
        width,
        (height - CENTRE_HEADER_H - footer_h).max(80.0),
    );
    set_preview_anchor(None);
    pane = pane.child(centre_viewer_header(state, width)).child(body);
    if footer_h > 0.0 {
        pane = pane.child(centre_viewer_footer(state, width));
    }
    pane
}
