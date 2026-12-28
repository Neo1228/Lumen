//! Chrome around the editor text: the find / replace / go-to-line / rename bar, the footer with
//! mode, position, format and problem counts, the problems list, and the hover and completion
//! popups.

use crate::icons::AppIcon;
use crate::state::i18n::Arg;
use crate::state::{
    BarAction, BarKind, BarView, CompletionView, EDITOR_BAR_ERROR_H, EDITOR_BAR_H, EDITOR_FOOTER_H,
    EditorStatusPicker, HoverPopup, PROBLEM_ROW_H, PROBLEM_ROWS, ProblemRow, SemanticClass,
    SemanticSpan,
};
use crate::theme_tokens::fg_u8;
use crate::view::chat::code::highlight_with_carry;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::metrics::COMPACT_BUTTON_PAD_X_PX;
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px};
use crate::view::theme::{ALPHA_FADED, ALPHA_MUTED, ALPHA_TRACK};
use crate::view::theme::{
    ALPHA_SOFT, FS_CAPTION, FS_SMALL, RADIUS_XS, accent, code_cmt, code_fn, code_kw, code_num,
    code_str, code_text, divider, edges, fg_text, muted,
};
use crate::view::widgets::{is_hovered, small_button, spacer};
use lumen_framework::FontWeight;

use super::viewer_editor_lsp::{layout, markdown_row, popup_shell, rows_height, rows_width};

/// Colour of a semantic token class, using the existing syntax-highlighter palette.
fn semantic_color(class: SemanticClass) -> Color {
    match class {
        SemanticClass::Keyword | SemanticClass::Operator => code_kw(),
        SemanticClass::String => code_str(),
        SemanticClass::Number => code_num(),
        SemanticClass::Comment => code_cmt(),
        SemanticClass::Function => code_fn(),
        SemanticClass::Type => accent(),
        SemanticClass::Variable => code_text(),
    }
}

/// Non-selectable dim virtual text drawn out of flow at `x` (shared by inlay hints and inline
/// values). Uses the editor's mono measure; no key or handler, so clicks and selections ignore it.
pub(super) fn virtual_text_overlay(text: &str, x: f32, height: f32, size: f32) -> El {
    let width = (mono_width(text, size) + 1.0).max(1.0);
    El::mono(text.to_owned(), size, muted())
        .size(Size::Fixed(width), Size::Fixed(height))
        .absolute(x, 0.0)
}

/// The code text of one wrapped row, with semantic tokens when the server sent any (else the
/// built-in highlighter), plus inlay hints as non-selectable overlay text after their anchor
/// column. Overlays are absolutely placed from the same mono measure so caret/column mapping and
/// the row's flow layout are unchanged.
pub(super) fn editor_line_code(
    state: &State,
    editing: bool,
    line_index: usize,
    chunk_info: (&str, (usize, usize), bool),
    (lang, carry): (&str, crate::state::Carry),
    size: f32,
    height: f32,
) -> El {
    let (chunk, chunk_range, last_chunk) = chunk_info;
    let prefs = state.settings_ui().prefs();
    let family = prefs.editor_font_family();
    let weight = FontWeight::from_value(prefs.editor_font_weight());
    let ligatures = prefs.editor_ligatures_enabled();
    let code = |text: String, color: Color| {
        let mut el = El::mono(text, size, color)
            .ligatures(ligatures)
            .weight(weight);
        if let Some(family) = family {
            el = el.font_family(family);
        }
        el
    };
    let mut out = row()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .gap(0.0)
        .align(Align::Start);
    let spans: &[SemanticSpan] = if editing {
        state.editor_semantic_tokens(line_index)
    } else {
        &[]
    };
    // Only editing rows with semantic tokens or overlays need the chunk as chars;
    // a read-only viewer line would just allocate (and drop) a Vec<char> per frame.
    let owned: Vec<char> = if editing {
        chunk.chars().collect()
    } else {
        Vec::new()
    };
    let has_tokens = spans
        .iter()
        .any(|span| span.from < chunk_range.1 && span.to > chunk_range.0);
    if !has_tokens {
        for (text, color) in highlight_with_carry(chunk, lang, carry) {
            if text.is_empty() {
                continue;
            }
            let width = mono_width(&text, size) + 0.35;
            out =
                out.child(code(text, color).size(Size::Fixed(width.max(1.0)), Size::Fixed(height)));
        }
    } else {
        let mut colors = vec![code_text(); owned.len()];
        for span in spans {
            let from = span.from.saturating_sub(chunk_range.0).min(owned.len());
            let to = span.to.saturating_sub(chunk_range.0).min(owned.len());
            if from >= to {
                continue;
            }
            let color = semantic_color(span.class);
            for slot in &mut colors[from..to] {
                *slot = color;
            }
        }
        let mut at = 0usize;
        while at < owned.len() {
            let color = colors[at];
            let start = at;
            at += 1;
            while at < owned.len() && colors[at] == color {
                at += 1;
            }
            let run: String = owned[start..at].iter().collect();
            let width = mono_width(&run, size) + 0.35;
            out =
                out.child(code(run, color).size(Size::Fixed(width.max(1.0)), Size::Fixed(height)));
        }
    }
    if editing {
        for hint in state.editor_inlay_hints(line_index) {
            if hint.col < chunk_range.0
                || !(hint.col < chunk_range.1 || (last_chunk && hint.col <= chunk_range.1))
            {
                continue;
            }
            let offset = (hint.col - chunk_range.0).min(owned.len());
            let prefix: String = owned[..offset].iter().collect();
            let pad = if hint.padding_left { 2.0 } else { 0.0 };
            out = out.child(virtual_text_overlay(
                &hint.label,
                mono_width(&prefix, size) + pad,
                height,
                size,
            ));
        }
    }
    if editing
        && let Some((line, column, text)) = state.editor_preedit()
        && line == line_index
        && column >= chunk_range.0
        && (column < chunk_range.1 || (last_chunk && column <= chunk_range.1))
    {
        let prefix: String = owned[..(column - chunk_range.0).min(owned.len())]
            .iter()
            .collect();
        let width = (mono_width(text, size) + 1.0).max(1.0);
        out = out.child(
            col()
                .size(Size::Fixed(width), Size::Fixed(height))
                .fill(t().background)
                .absolute(mono_width(&prefix, size), 0.0)
                .child(
                    El::mono(text.to_owned(), size, code_text())
                        .size(Size::Fixed(width), Size::Fixed(height - 2.0)),
                )
                .child(
                    row()
                        .size(Size::Fixed(width), Size::Fixed(1.0))
                        .fill(code_text()),
                ),
        );
    }
    if editing
        && last_chunk
        && let Some(value) = state.editor_inline_value(line_index)
    {
        out = out.child(virtual_text_overlay(
            &value,
            mono_width(chunk, size) + 6.0,
            height,
            size,
        ));
    }
    out
}

/// Colour of a diagnostic by LSP severity (1 error, 2 warning, 3 information, 4 hint).
pub(super) fn severity_color(severity: u8) -> Color {
    match severity {
        1 => t().destructive,
        2 => t().warning_text,
        3 => t().callout_note,
        _ => muted(),
    }
}

fn toggle(
    state: &State,
    label: &str,
    key: &'static str,
    help: &str,
    on: bool,
    action: BarAction,
) -> El {
    let width = (text_width_px(label, FS_SMALL, true) + COMPACT_BUTTON_PAD_X_PX).max(26.0);
    let mut button = small_button(state, label, key, width)
        .label(help)
        .on_press(move |s: &mut State| s.bar_action(action));
    if on {
        button = button
            .border(fg_u8(ALPHA_FADED), 1.0)
            .fill(fg_u8(ALPHA_SOFT));
    }
    button
}

fn input_box(
    text: &str,
    focused: bool,
    placeholder: &str,
    width: f32,
    key: &'static str,
    action: BarAction,
) -> El {
    let shown_budget = (width - 16.0).max(20.0);
    let shown = if text.is_empty() && !focused {
        fit_text(placeholder, FS_SMALL, shown_budget, false)
    } else {
        // The tail of the text stays visible, with a caret mark when this input has the focus.
        let mut tail: String = text
            .chars()
            .rev()
            .take(((shown_budget / 7.0) as usize).max(4))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if focused {
            tail.push('\u{2502}');
        }
        tail
    };
    let color = if text.is_empty() && !focused {
        muted()
    } else {
        fg_text()
    };
    crate::view::widgets::press::Pressable::new(key, placeholder)
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(22.0))
        .radius(RADIUS_XS)
        .border(
            if focused {
                fg_u8(ALPHA_MUTED)
            } else {
                fg_u8(ALPHA_TRACK)
            },
            1.0,
        )
        .padding(Edges::xy(6.0, 0.0))
        .align(Align::Center)
        .child(El::mono(shown, 12.0, color).size(Size::Grow(1.0), Size::Fixed(16.0)))
        .on_press(move |s: &mut State| s.bar_action(action))
}

/// One row standing in for a closed fold: its line count and the first hidden line's text.
pub(super) fn fold_placeholder(lines: usize, first_line: &str) -> String {
    tr_args(
        "a11y_i18n.plural.inspector.editor.fold_placeholder",
        &[
            ("lines", Arg::Usize(lines)),
            ("first_line", Arg::Str(first_line)),
        ],
    )
}

/// An icon button of the find bar.
fn bar_icon(state: &State, icon: AppIcon, key: &str, label: &str) -> El {
    crate::view::widgets::icon_button(state, icon, key, label, 14.0, muted())
}

/// The bar above the text: one row for find, go to line and rename, two for replace.
pub(super) fn editor_bar(state: &State, view: &BarView, width: f32) -> El {
    let bar = &view.bar;
    let inner = (width - 20.0).max(120.0);
    let mut first = row()
        .size(Size::Grow(1.0), Size::Fixed(EDITOR_BAR_H))
        .gap(4.0)
        .align(Align::Center);
    match bar.kind {
        BarKind::GotoLine => {
            first = first
                .child(
                    El::text(tr("inspector.editor.go_to_line"), FS_SMALL, muted())
                        .size(Size::Fixed(64.0), Size::Fixed(16.0)),
                )
                .child(input_box(
                    &bar.goto,
                    true,
                    &tr("inspector.editor.placeholder_goto"),
                    (inner - 140.0).clamp(80.0, 240.0),
                    "bar.goto",
                    BarAction::FocusQuery,
                ));
        }
        BarKind::Rename => {
            first = first
                .child(
                    El::text(tr("inspector.editor.rename_to"), FS_SMALL, muted())
                        .size(Size::Fixed(64.0), Size::Fixed(16.0)),
                )
                .child(input_box(
                    &bar.query,
                    true,
                    &tr("inspector.editor.new_name"),
                    (inner - 140.0).clamp(80.0, 240.0),
                    "bar.rename",
                    BarAction::FocusQuery,
                ));
        }
        BarKind::Find | BarKind::Replace => {
            let focused_query = bar.focus == crate::state::BarField::Query;
            let count = match (view.current, view.total) {
                _ if bar.error.is_some() => tr("inspector.editor.invalid"),
                (_, 0) if bar.query.is_empty() => String::new(),
                (_, 0) => tr("inspector.editor.no_match"),
                (Some(current), total) => tr_args(
                    "inspector.editor.match_count",
                    &[
                        ("current", Arg::Usize(current)),
                        ("total", Arg::Usize(total)),
                        ("plus", Arg::Str(if view.capped { "+" } else { "" })),
                    ],
                ),
                (None, total) => format!("{total}{}", if view.capped { "+" } else { "" }),
            };
            let count_w = 52.0;
            // Toggles (up to 30 each), the count, prev/next/select-all/close buttons and all
            // nine gaps: the field takes what is left so the close button stays inside the bar.
            let field_w =
                (inner - 3.0 * 30.0 - count_w - 4.0 * 26.0 - 9.0 * 4.0).clamp(40.0, 260.0);
            first = first
                .child(input_box(
                    &bar.query,
                    focused_query,
                    &tr("inspector.editor.find"),
                    field_w,
                    "bar.query",
                    BarAction::FocusQuery,
                ))
                .child(toggle(
                    state,
                    "Aa",
                    "bar.case",
                    &tr("inspector.editor.match_case"),
                    bar.options.case_sensitive,
                    BarAction::ToggleCase,
                ))
                .child(toggle(
                    state,
                    "W",
                    "bar.word",
                    &tr("inspector.editor.whole_word"),
                    bar.options.whole_word,
                    BarAction::ToggleWord,
                ))
                .child(toggle(
                    state,
                    ".*",
                    "bar.regex",
                    &tr("inspector.editor.regular_expression"),
                    bar.options.regex,
                    BarAction::ToggleRegex,
                ))
                .child(
                    El::text(
                        count,
                        FS_CAPTION,
                        if bar.error.is_some() || (view.total == 0 && !bar.query.is_empty()) {
                            t().destructive
                        } else {
                            muted()
                        },
                    )
                    .size(Size::Fixed(count_w), Size::Fixed(16.0)),
                )
                .child(
                    bar_icon(
                        state,
                        AppIcon::ArrowUp,
                        "bar.prev",
                        &tr("inspector.editor.prev_match"),
                    )
                    .on_press(|s: &mut State| s.bar_action(BarAction::Previous)),
                )
                .child(
                    bar_icon(
                        state,
                        AppIcon::ArrowDown,
                        "bar.next",
                        &tr("inspector.editor.next_match"),
                    )
                    .on_press(|s: &mut State| s.bar_action(BarAction::Next)),
                )
                .child(
                    bar_icon(
                        state,
                        AppIcon::ListChecks,
                        "bar.select_all",
                        &tr("inspector.editor.select_all_matches"),
                    )
                    .on_press(|s: &mut State| s.bar_action(BarAction::SelectAllMatches)),
                );
        }
    }
    first = first.child(spacer()).child(
        bar_icon(
            state,
            AppIcon::Close,
            "bar.close",
            &tr("inspector.editor.close"),
        )
        .on_press(|s: &mut State| s.bar_action(BarAction::Close)),
    );
    let mut bar_col = col()
        .key("editor.bar")
        .role("group")
        .label(match bar.kind {
            BarKind::Find => tr("inspector.editor.find_in_file"),
            BarKind::Replace => tr("inspector.editor.find_and_replace"),
            BarKind::GotoLine => tr("inspector.editor.go_to_line"),
            BarKind::Rename => tr("inspector.editor.rename_symbol"),
        })
        .size(Size::Grow(1.0), Size::Fixed(bar.height()))
        .padding(Edges::xy(10.0, 0.0))
        .fill(fg_u8(ALPHA_SOFT))
        .child(first);
    if bar.kind == BarKind::Replace {
        let focused = bar.focus == crate::state::BarField::Replacement;
        let field_w = (inner - 2.0 * 66.0 - 3.0 * 6.0).clamp(60.0, 260.0);
        bar_col = bar_col.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(EDITOR_BAR_H - 4.0))
                .gap(6.0)
                .align(Align::Center)
                .child(input_box(
                    &bar.replacement,
                    focused,
                    &tr("inspector.editor.replace"),
                    field_w,
                    "bar.replacement",
                    BarAction::FocusReplacement,
                ))
                .child(
                    small_button(state, &tr("inspector.editor.replace"), "bar.replace", 62.0)
                        .on_press(|s: &mut State| s.bar_action(BarAction::Replace)),
                )
                .child(
                    small_button(state, &tr("inspector.editor.all"), "bar.replace_all", 40.0)
                        .label(tr("inspector.editor.replace_all"))
                        .on_press(|s: &mut State| s.bar_action(BarAction::ReplaceAll)),
                ),
        );
    }
    if let Some(error) = bar
        .error
        .as_deref()
        .filter(|_| matches!(bar.kind, BarKind::Find | BarKind::Replace))
    {
        let message = tr_args(
            "editor_files.search.invalid_pattern",
            &[("error", Arg::Str(error))],
        );
        bar_col = bar_col.child(
            row()
                .key("bar.error")
                .role("status")
                .label(message.clone())
                .size(Size::Grow(1.0), Size::Fixed(EDITOR_BAR_ERROR_H))
                .child(
                    El::text(
                        fit_text(&message, FS_CAPTION, inner, false),
                        FS_CAPTION,
                        t().destructive,
                    )
                    .size(Size::Grow(1.0), Size::Fixed(14.0)),
                ),
        );
    }
    bar_col
}

/// The line under the editor text.
pub(super) fn editor_footer(state: &State, width: f32) -> Option<El> {
    let footer = state.editor_footer()?;
    let mut left = row()
        .size(Size::Grow(1.0), Size::Fixed(EDITOR_FOOTER_H))
        .gap(8.0)
        .align(Align::Center);
    if let Some(mode) = footer.mode {
        let chip_w = text_width_px(mode, FS_CAPTION, true) + 12.0;
        left = left.child(
            row()
                .size(Size::Fixed(chip_w), Size::Fixed(16.0))
                .radius(RADIUS_XS)
                .fill(fg_u8(ALPHA_TRACK))
                .center()
                .child(
                    El::text(mode, FS_CAPTION, fg_text())
                        .medium()
                        .size(Size::Fixed(chip_w - 6.0), Size::Fixed(16.0)),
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
    let line_w = (text_width_px(&line_label, FS_CAPTION, false) + 4.0).ceil();
    let eol_w = (text_width_px(footer.eol, FS_CAPTION, false) + 16.0)
        .max(40.0)
        .ceil();
    let encoding_w = (text_width_px(footer.encoding, FS_CAPTION, false) + 16.0)
        .max(56.0)
        .ceil();
    let indent_w = (text_width_px(&footer.indent, FS_CAPTION, false) + 16.0)
        .max(56.0)
        .ceil();
    let problems_label = format!("\u{25cf} {}  \u{25cf} {}", footer.errors, footer.warnings);
    let problems_w = text_width_px(&problems_label, FS_CAPTION, false) + 12.0;
    let server_label = match (&footer.server, footer.indexing) {
        (Some(server), true) => {
            tr_args("inspector.editor.indexing", &[("server", Arg::Str(server))])
        }
        (Some(server), false) => server.clone(),
        (None, _) => tr("inspector.editor.no_language_server"),
    };
    let mode_w = footer
        .mode
        .map_or(0.0, |m| text_width_px(m, FS_CAPTION, true) + 12.0);
    // Fit the footer to its pane: the language server name goes first, then the gaps tighten,
    // then the line and column. The status segments always stay, so the pickers stay reachable.
    let inner = (width - 20.0).max(0.0);
    let segments_w = eol_w + encoding_w + indent_w;
    let min_left = 30.0;
    let need = |gap: f32, server: f32, line: f32| {
        let items = 4.0 + f32::from(server > 0.0) + f32::from(line > 0.0);
        min_left + problems_w + server + line + segments_w + gap * (items - 1.0)
    };
    let server_natural = (text_width_px(&server_label, FS_CAPTION, false) + 8.0).min(width * 0.25);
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
                fit_text(&footer.command, FS_CAPTION, command_w, true),
                12.0,
                fg_text(),
            )
            .size(Size::Fixed(command_w), Size::Fixed(16.0)),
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
            .size(Size::Fixed(problems_w), Size::Fixed(24.0))
            .radius(RADIUS_XS)
            .align(Align::Center)
            .padding(Edges::xy(4.0, 0.0))
            .child(
                El::text(
                    problems_label,
                    FS_CAPTION,
                    if footer.errors > 0 {
                        t().destructive
                    } else if footer.warnings > 0 {
                        t().warning_text
                    } else {
                        muted()
                    },
                )
                .size(Size::Fixed(problems_w - 8.0), Size::Fixed(16.0)),
            ),
        |s: &mut State| s.toggle_problems(),
    );
    Some(
        row()
            .key("editor.footer")
            .role("status")
            .label(tr("inspector.editor.editor_status"))
            .size(Size::Grow(1.0), Size::Fixed(EDITOR_FOOTER_H))
            .padding(Edges::xy(10.0, 0.0))
            .gap(gap)
            .align(Align::Center)
            .child(left)
            .child(problems)
            .children((server_w > 0.0).then(|| {
                El::text(
                    server_label,
                    FS_CAPTION,
                    if footer.indexing {
                        t().warning_text
                    } else {
                        muted()
                    },
                )
                .size(Size::Fixed(server_w), Size::Fixed(16.0))
            }))
            .children((line_w > 0.0).then(|| {
                El::text(line_label, FS_CAPTION, muted())
                    .size(Size::Fixed(line_w), Size::Fixed(16.0))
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
fn status_segment(
    state: &State,
    key: &str,
    label: &str,
    width: f32,
    picker: EditorStatusPicker,
) -> El {
    let active = state.editor_status_picker() == Some(picker);
    let hovered = is_hovered(state, key);
    let shown = fit_text(label, FS_CAPTION, (width - 8.0).max(20.0), false);
    let shown_w = text_width_px(&shown, FS_CAPTION, false).ceil();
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
            .size(Size::Fixed(width), Size::Fixed(24.0))
            .border(if active { accent() } else { Color::TRANSPARENT }, 1.0)
            .radius(RADIUS_XS)
            .center()
            .child(
                El::text(shown, FS_CAPTION, if active { fg_text() } else { muted() })
                    .size(Size::Fixed(shown_w), Size::Fixed(16.0)),
            ),
        move |s: &mut State| s.toggle_editor_status_picker(picker),
    )
}

/// One-line option bar shown above the footer while a status picker is open.
pub(super) fn editor_status_picker_bar(state: &State, width: f32) -> El {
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
        .size(Size::Grow(1.0), Size::Fixed(28.0))
        .fill(fg_u8(ALPHA_SOFT))
        .padding(edges(10.0, 0.0, 8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(El::text(title.clone(), FS_CAPTION, muted()).size(
            Size::Fixed(text_width_px(&title, FS_CAPTION, false) + 6.0),
            Size::Fixed(16.0),
        ));
    // Every option is as wide as the widest, so they read as one set.
    let w = options
        .iter()
        .map(|(label, _)| text_width_px(label, FS_CAPTION, false) + 16.0)
        .fold(40.0_f32, f32::max)
        .ceil();
    for (index, (label, active)) in options.iter().enumerate() {
        let key = format!("editor.status.option.{index}");
        let hovered = is_hovered(state, &key);
        let shown = fit_text(label, FS_CAPTION, (w - 10.0).max(20.0), false);
        let shown_w = text_width_px(&shown, FS_CAPTION, false).ceil();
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
                    .size(Size::Fixed(w), Size::Fixed(24.0))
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
                        El::text(shown, FS_CAPTION, if *active { fg_text() } else { muted() })
                            .size(Size::Fixed(shown_w), Size::Fixed(16.0)),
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
                    .size(Size::Fixed(24.0), Size::Fixed(24.0))
                    .radius(RADIUS_XS)
                    .center()
                    .child(
                        El::text("×", FS_SMALL, muted()).size(Size::Fixed(10.0), Size::Fixed(18.0)),
                    ),
                |s: &mut State| s.close_editor_status_picker(),
            ),
    )
}

/// The problems list under the text (opened from the footer).
pub(super) fn problems_panel(state: &State, width: f32) -> El {
    let rows: Vec<ProblemRow> = state.editor_problems();
    let mut panel = col()
        .key("editor.problems.panel")
        .role("list")
        .label(tr("inspector.editor.problems"))
        .size(
            Size::Grow(1.0),
            Size::Fixed(24.0 + rows.len().clamp(1, PROBLEM_ROWS) as f32 * PROBLEM_ROW_H),
        )
        .fill(fg_u8(ALPHA_SOFT))
        .child(
            El::text(
                tr_args(
                    "inspector.editor.problems_count",
                    &[("n", Arg::Usize(rows.len()))],
                ),
                FS_CAPTION,
                muted(),
            )
            .size(Size::Grow(1.0), Size::Fixed(24.0))
            .padding(Edges::xy(10.0, 4.0)),
        );
    if rows.is_empty() {
        return panel.child(
            El::text(tr("inspector.editor.no_problems"), FS_CAPTION, muted())
                .size(Size::Grow(1.0), Size::Fixed(PROBLEM_ROW_H))
                .padding(Edges::xy(10.0, 3.0)),
        );
    }
    for (index, problem) in rows.iter().take(PROBLEM_ROWS).enumerate() {
        let position = format!("{}:{}", problem.line + 1, problem.column + 1);
        let file_w = if problem.file.is_empty() {
            0.0
        } else {
            (width * 0.28).clamp(60.0, 180.0)
        };
        let message_w = (width - 20.0 - 64.0 - 24.0 - file_w).max(40.0);
        panel = panel.child(
            crate::view::widgets::press::Pressable::new(
                format!("problem.{index}"),
                tr_args(
                    "inspector.editor.go_to_problem",
                    &[("n", Arg::Usize(index + 1))],
                ),
            )
            .build(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(PROBLEM_ROW_H))
                    .padding(Edges::xy(10.0, 0.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .child(
                        row()
                            .size(Size::Fixed(8.0), Size::Fixed(8.0))
                            .radius(RADIUS_XS)
                            .fill(severity_color(problem.severity)),
                    )
                    .child(
                        El::mono(position, 12.0, muted())
                            .size(Size::Fixed(56.0), Size::Fixed(16.0)),
                    )
                    .child(
                        El::text(
                            fit_text(&problem.message, FS_SMALL, message_w, false),
                            FS_SMALL,
                            fg_text(),
                        )
                        .size(Size::Fixed(message_w), Size::Fixed(16.0)),
                    )
                    .children((file_w > 0.0).then(|| {
                        El::text(
                            fit_text(&problem.file, FS_CAPTION, file_w, false),
                            FS_CAPTION,
                            muted(),
                        )
                        .size(Size::Fixed(file_w), Size::Fixed(14.0))
                    })),
                move |s: &mut State| s.jump_to_problem(index),
            ),
        );
    }
    panel
}

/// Wrap `text` to lines of at most `chars` characters (hover text is prose and code).
fn wrap_lines(text: &str, chars: usize, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        for word in line.split_inclusive(' ') {
            if current.chars().count() + word.chars().count() > chars && !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current.push_str(word);
        }
        out.push(current);
        if out.len() >= max_lines {
            break;
        }
    }
    out.truncate(max_lines);
    out
}

/// Hover text in a box under the caret: Markdown drawn as code, headings, bullets and prose.
pub(super) fn hover_popup(hover: &HoverPopup, width: f32, x: f32, y: f32) -> El {
    let max_w = (width - 40.0).clamp(160.0, 520.0);
    let rows = layout(&hover.blocks, max_w - 16.0, 14);
    let w = (rows_width(&rows) + 24.0).clamp(120.0, (width - 20.0).max(120.0));
    let h = rows_height(&rows) + 10.0;
    let mut shell = popup_shell(w, h)
        .key("editor.hover")
        .role("tooltip")
        .label(tr("inspector.editor.hover"))
        .absolute(x.min((width - w - 8.0).max(0.0)), y);
    for line in &rows {
        shell = shell.child(markdown_row(line));
    }
    shell
}

/// The completion list under the word being completed.
pub(super) fn completion_popup(view: &CompletionView, width: f32, x: f32, y: f32) -> El {
    let w = (width - 24.0).clamp(160.0, 380.0);
    let docs = view
        .documentation
        .as_deref()
        .map(|d| wrap_lines(d, ((w - 16.0) / 6.5) as usize, 3))
        .unwrap_or_default();
    let h = view.rows.len() as f32 * 20.0
        + 8.0
        + if docs.is_empty() {
            0.0
        } else {
            docs.len() as f32 * 15.0 + 8.0
        };
    let mut shell = popup_shell(w, h)
        .key("editor.completion")
        .role("listbox")
        .label(tr("inspector.editor.completions"))
        .absolute(x.min((width - w - 8.0).max(0.0)), y)
        .padding(Edges::xy(4.0, 4.0));
    for row_item in &view.rows {
        let detail_w = (w * 0.38).min(140.0);
        let label_w = w - 8.0 - 22.0 - detail_w - 8.0;
        shell = shell.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .radius(RADIUS_XS)
                .fill(if row_item.selected {
                    fg_u8(ALPHA_TRACK)
                } else {
                    Color::TRANSPARENT
                })
                .padding(Edges::xy(4.0, 0.0))
                .gap(6.0)
                .align(Align::Center)
                .child(
                    El::mono(row_item.kind.to_string(), 11.0, muted())
                        .size(Size::Fixed(14.0), Size::Fixed(14.0)),
                )
                .child(
                    El::mono(
                        fit_text(&row_item.label, 12.0, label_w, true),
                        12.0,
                        fg_text(),
                    )
                    .size(Size::Fixed(label_w.max(20.0)), Size::Fixed(16.0)),
                )
                .child(
                    El::text(
                        fit_text(&row_item.detail, FS_CAPTION, detail_w, false),
                        FS_CAPTION,
                        muted(),
                    )
                    .size(Size::Fixed(detail_w), Size::Fixed(14.0)),
                ),
        );
    }
    for line in docs {
        shell = shell.child(
            El::text(line, FS_CAPTION, muted())
                .size(Size::Grow(1.0), Size::Fixed(15.0))
                .padding(Edges::xy(4.0, 0.0)),
        );
    }
    shell
}

/// Underline segments of a diagnostic: a zigzag drawn with short bars (no curves in the scene).
pub(super) fn squiggle(from_x: f32, to_x: f32, color: Color) -> Vec<El> {
    let mut out = Vec::new();
    let mut x = from_x;
    let mut up = false;
    while x < to_x && out.len() < 600 {
        let w = 1.0_f32.min(to_x - x);
        out.push(
            row()
                .size(Size::Fixed(w), Size::Fixed(1.0))
                .fill(color)
                .absolute(x, if up { 16.5 } else { 17.5 }),
        );
        x += 1.0;
        up = !up;
    }
    out
}

/// A divider line under a bar or above the footer.
pub(super) fn rule() -> El {
    crate::view::widgets::hairline(divider(), 1.0)
}
