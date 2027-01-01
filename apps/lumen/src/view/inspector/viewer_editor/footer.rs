//! The editor footer: status segments and their picker bar.

use super::*;
use crate::view::theme::{
    ALPHA_SOFT, ALPHA_TRACK, CONTROL, CONTROL_COMPACT, FS_SMALL, LINE_H_SMALL, RADIUS_XS, SPACE_MD,
    SPACE_SM, SPACE_XS, edges, fg_text,
};

/// The line under the editor text.
pub(in crate::view::inspector) fn editor_footer(state: &State, width: f32) -> Option<El> {
    let footer = state.editor_footer()?;
    let mut left = row()
        .size(Size::Grow(1.0), Size::Fixed(EDITOR_FOOTER_H))
        .gap(SPACE_MD)
        .align(Align::Center);
    if let Some(mode) = footer.mode {
        let chip_w = text_width_px(mode, FS_SMALL, true) + 12.0;
        left = left.child(
            row()
                .size(Size::Fixed(chip_w), Size::Fixed(LINE_H_SMALL))
                .radius(RADIUS_XS)
                .fill(fg_u8(ALPHA_TRACK))
                .center()
                .child(
                    El::text(mode, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Fixed(chip_w - 6.0), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    let line_label = tr_args(
        "inspector.editor.line_col",
        &[
            ("line", Arg::Str(&footer.line.to_string())),
            ("col", Arg::Str(&footer.column.to_string())),
        ],
    );
    let line_w = (text_width_px(&line_label, FS_SMALL, false) + 4.0).ceil();
    let eol_w = (text_width_px(footer.eol, FS_SMALL, false) + 16.0)
        .max(40.0)
        .ceil();
    let encoding_w = (text_width_px(footer.encoding, FS_SMALL, false) + 16.0)
        .max(56.0)
        .ceil();
    let indent_w = (text_width_px(&footer.indent, FS_SMALL, false) + 16.0)
        .max(56.0)
        .ceil();
    let problems_label = format!("\u{25cf} {}  \u{25cf} {}", footer.errors, footer.warnings);
    let problems_w = text_width_px(&problems_label, FS_SMALL, false) + 12.0;
    let server_label = match (&footer.server, footer.indexing) {
        (Some(server), true) => {
            tr_args("inspector.editor.indexing", &[("server", Arg::Str(server))])
        }
        (Some(server), false) => server.clone(),
        (None, _) => tr("inspector.editor.no_language_server"),
    };
    let mode_w = footer
        .mode
        .map_or(0.0, |m| text_width_px(m, FS_SMALL, true) + 12.0);
    // Fit the footer to its pane: the language server name goes first, then the gaps tighten,
    // then the line and column. The status segments always stay, so the pickers stay reachable.
    let inner = (width - 20.0).max(0.0);
    let segments_w = eol_w + encoding_w + indent_w;
    let min_left = 30.0;
    let need = |gap: f32, server: f32, line: f32| {
        let items = 4.0 + f32::from(server > 0.0) + f32::from(line > 0.0);
        min_left + problems_w + server + line + segments_w + gap * (items - 1.0)
    };
    let server_natural = (text_width_px(&server_label, FS_SMALL, false) + 8.0).min(width * 0.25);
    let mut gap = 8.0_f32;
    let mut server_w = server_natural;
    let mut line_w = line_w;
    if need(gap, server_w, line_w) > inner {
        server_w = 0.0;
    }
    if need(gap, server_w, line_w) > inner {
        gap = 4.0;
    }
    if need(gap, server_w, line_w) > inner {
        line_w = 0.0;
    }
    let shown_items = 4.0 + f32::from(server_w > 0.0) + f32::from(line_w > 0.0);
    let command_w = (inner
        - problems_w
        - server_w
        - line_w
        - segments_w
        - gap * (shown_items - 1.0)
        - mode_w
        - if mode_w > 0.0 { gap } else { 0.0 })
    .max(30.0);
    if !footer.command.is_empty() {
        left = left.child(
            El::mono(
                fit_text(&footer.command, FS_SMALL, command_w, true),
                FS_SMALL,
                fg_text(),
            )
            .size(Size::Fixed(command_w), Size::Fixed(LINE_H_SMALL)),
        );
    } else {
        left = left.child(spacer());
    }
    let problems = crate::view::widgets::press::Pressable::new(
        "editor.problems",
        tr("inspector.editor.problems"),
    )
    .build(
        row()
            .label(tr("inspector.editor.toggle_problems"))
            .size(Size::Fixed(problems_w), Size::Fixed(CONTROL_COMPACT))
            .radius(RADIUS_XS)
            .align(Align::Center)
            .padding(Edges::xy(SPACE_XS, 0.0))
            .child(
                El::text(
                    problems_label,
                    FS_SMALL,
                    if footer.errors > 0 {
                        t().danger
                    } else if footer.warnings > 0 {
                        t().warning
                    } else {
                        muted()
                    },
                )
                .size(Size::Fixed(problems_w - 8.0), Size::Fixed(LINE_H_SMALL)),
            ),
        |s: &mut State| s.toggle_problems(),
    );
    Some(
        row()
            .key("editor.footer")
            .role("status")
            .label(tr("inspector.editor.editor_status"))
            .size(Size::Grow(1.0), Size::Fixed(EDITOR_FOOTER_H))
            .padding(Edges::xy(SPACE_MD, 0.0))
            .gap(gap)
            .align(Align::Center)
            .child(left)
            .child(problems)
            .children((server_w > 0.0).then(|| {
                El::text(
                    server_label,
                    FS_SMALL,
                    if footer.indexing {
                        t().warning
                    } else {
                        muted()
                    },
                )
                .size(Size::Fixed(server_w), Size::Fixed(LINE_H_SMALL))
            }))
            .children((line_w > 0.0).then(|| {
                El::text(line_label, FS_SMALL, muted())
                    .size(Size::Fixed(line_w), Size::Fixed(LINE_H_SMALL))
            }))
            .child(status_segment(
                state,
                "editor.status.eol",
                footer.eol,
                eol_w,
                EditorStatusPicker::Eol,
            ))
            .child(status_segment(
                state,
                "editor.status.encoding",
                footer.encoding,
                encoding_w,
                EditorStatusPicker::Encoding,
            ))
            .child(status_segment(
                state,
                "editor.status.indent",
                &footer.indent,
                indent_w,
                EditorStatusPicker::Indent,
            )),
    )
}

/// One clickable status segment in the editor footer.
pub(super) fn status_segment(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    picker: EditorStatusPicker,
) -> El {
    let active = state.editor_status_picker() == Some(picker);
    let hovered = is_hovered(state, key);
    let shown = fit_text(label, FS_SMALL, (width - 8.0).max(20.0), false);
    let shown_w = text_width_px(&shown, FS_SMALL, false).ceil();
    crate::view::widgets::press::Pressable::new(
        key,
        tr_args(
            "inspector.editor.segment_status",
            &[("label", Arg::Str(label))],
        ),
    )
    .rest(if active {
        fg_u8(ALPHA_SOFT)
    } else if hovered {
        fg_u8(crate::view::theme::ALPHA_ROW_HOVER)
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .label(tr_args(
                "inspector.editor.change_segment",
                &[("label", Arg::Str(label))],
            ))
            .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
            .border(if active { accent() } else { Color::TRANSPARENT }, 1.0)
            .radius(RADIUS_XS)
            .center()
            .child(
                El::text(shown, FS_SMALL, if active { fg_text() } else { muted() })
                    .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
            ),
        move |s: &mut State| s.toggle_editor_status_picker(picker),
    )
}

/// One-line option bar shown above the footer while a status picker is open.
pub(in crate::view::inspector) fn editor_status_picker_bar(state: &State, width: f32) -> El {
    let picker = state.editor_status_picker();
    let title = match picker {
        Some(EditorStatusPicker::Eol) => tr("inspector.editor.picker_eol"),
        Some(EditorStatusPicker::Encoding) => tr("inspector.editor.picker_encoding"),
        Some(EditorStatusPicker::Indent) => tr("inspector.editor.picker_indent"),
        None => String::new(),
    };
    let options = state.editor_status_picker_options();
    let mut bar = row()
        .key("editor.status.picker")
        .role("listbox")
        .label(title.clone())
        .size(Size::Grow(1.0), Size::Fixed(CONTROL))
        .fill(fg_u8(ALPHA_SOFT))
        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(El::text(title.clone(), FS_SMALL, muted()).size(
            Size::Fixed(text_width_px(&title, FS_SMALL, false) + 6.0),
            Size::Fixed(LINE_H_SMALL),
        ));
    // Every option is as wide as the widest, so they read as one set.
    let w = options
        .iter()
        .map(|(label, _)| text_width_px(label, FS_SMALL, false) + 16.0)
        .fold(40.0_f32, f32::max)
        .ceil();
    for (index, (label, active)) in options.iter().enumerate() {
        let key = format!("editor.status.option.{index}");
        let hovered = is_hovered(state, &key);
        let shown = fit_text(label, FS_SMALL, (w - 10.0).max(20.0), false);
        let shown_w = text_width_px(&shown, FS_SMALL, false).ceil();
        bar = bar.child(
            crate::view::widgets::press::Pressable::new(
                key,
                tr_args(
                    "inspector.editor.picker_option",
                    &[("title", Arg::Str(&title)), ("label", Arg::Str(label))],
                ),
            )
            .rest(if *active {
                fg_u8(crate::view::theme::ALPHA_HOVER)
            } else if hovered {
                fg_u8(crate::view::theme::ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                    .border(
                        if *active {
                            accent()
                        } else {
                            Color::TRANSPARENT
                        },
                        1.0,
                    )
                    .radius(RADIUS_XS)
                    .center()
                    .child(
                        El::text(shown, FS_SMALL, if *active { fg_text() } else { muted() })
                            .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
                    ),
                move |s: &mut State| s.editor_status_picker_pick(index),
            ),
        );
    }
    let _ = width;
    bar.child(spacer()).child(
        crate::view::widgets::press::Pressable::new("editor.status.close", tr("picker.close"))
            .build(
                row()
                    .size(Size::Fixed(CONTROL_COMPACT), Size::Fixed(CONTROL_COMPACT))
                    .radius(RADIUS_XS)
                    .center()
                    .child(
                        El::text("×", FS_SMALL, muted())
                            .size(Size::Fixed(10.0), Size::Fixed(LINE_H_SMALL)),
                    ),
                |s: &mut State| s.close_editor_status_picker(),
            ),
    )
}
