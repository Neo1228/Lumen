//! Chrome around the editor text: the find / replace / go-to-line / rename bar, the footer with
//! mode, position, format and problem counts, the problems list, and the hover and completion
//! popups.

use crate::icons::AppIcon;
use crate::state::{
    BarAction, BarKind, BarView, CompletionView, EDITOR_BAR_ERROR_H, EDITOR_BAR_H, EDITOR_FOOTER_H,
    EditorStatusPicker, HoverPopup, PROBLEM_ROW_H, PROBLEM_ROWS, ProblemRow, SemanticClass,
    SemanticSpan,
};
use crate::theme_tokens::fg_u8;
use crate::view::chat::code::{self, highlight_with_carry};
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
use lumen_core::textlines::LineSource;
use lumen_framework::FontWeight;
use lumen_i18n::Arg;

use super::viewer_editor_lsp::{layout, markdown_row, popup_shell, rows_height, rows_width};

mod bar;
mod completion;
mod footer;
mod problems;

pub(super) use bar::editor_bar;
pub(super) use completion::{completion_popup, hover_popup};
pub(super) use footer::{editor_footer, editor_status_picker_bar};
pub(super) use problems::problems_panel;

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

/// The tree-sitter colours of `chunk` of the read-only viewer, which starts at column `start`.
fn tree_pieces(
    state: &State,
    lang: &str,
    line_index: usize,
    chunk: &str,
    start: usize,
) -> Option<Vec<(String, Color)>> {
    let lines = &state.inspector().viewer?.lines;
    let table = code::file(lang, lines)?;
    let colours = table.get(line_index)?.as_ref()?;
    let line = lines.line(line_index);
    let at = line
        .char_indices()
        .nth(start)
        .map_or(line.len(), |(at, _)| at);
    // A chunk with hidden characters is drawn spelled out, by the tokenizer.
    let same = line.get(at..)?.starts_with(chunk) && !lumen_core::visible::has_hidden(chunk);
    same.then(|| code::segments(lang, chunk, at, colours))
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
        let pieces = (!editing)
            .then(|| tree_pieces(state, lang, line_index, chunk, chunk_range.0))
            .flatten()
            .unwrap_or_else(|| highlight_with_carry(chunk, lang, carry));
        for (text, color) in pieces {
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
                .fill(t().surface)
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
        1 => t().danger,
        2 => t().warning,
        3 => t().info,
        _ => muted(),
    }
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
