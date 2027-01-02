//! Language-server popups of the editor: Markdown hover text, the signature popup and the list
//! (references, outline, symbols, code actions) that opens under the caret.

use crate::state::{
    LspMenuView, MdLine, MdLineKind, MdSpan, MdStyle, SignaturePopup, layout_markdown,
};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, mono_width, text_width_px};
use crate::view::theme::{
    ALPHA_DIM, ALPHA_PRESSED, ALPHA_TINT, ALPHA_TRACK, CONTROL_INNER, FS_CAPTION, FS_SMALL,
    HAIRLINE, LINE_H_SMALL, RADIUS_XS, SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XS, divider, fg_text,
    muted,
};
use crate::view::widgets::hairline;

/// Height of one row of popup text.
const ROW_H: f32 = LINE_H_SMALL;
/// Height of one row of a list.
const MENU_ROW_H: f32 = CONTROL_INNER;
/// Space between blocks of a document.
const GAP_H: f32 = SPACE_XS;
/// Height of a rule between blocks.
const RULE_H: f32 = 2.0 * SPACE_XS + HAIRLINE;

pub(super) fn popup_shell(width: f32, height: f32) -> El {
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().surface_raised)
        .layer(1)
        .border(fg_u8(ALPHA_DIM), 1.0)
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_MD, SPACE_XS))
}

/// Width of a run of Markdown text in its style.
fn measure(text: &str, style: MdStyle) -> f32 {
    match style {
        MdStyle::Code => mono_width(text, FS_SMALL),
        MdStyle::Bold => text_width_px(text, FS_SMALL, true),
        MdStyle::Plain | MdStyle::Italic | MdStyle::Link => text_width_px(text, FS_SMALL, false),
    }
}

/// Height of a laid-out document.
pub(super) fn rows_height(rows: &[MdLine]) -> f32 {
    rows.iter()
        .map(|row| match row.kind {
            MdLineKind::Gap => GAP_H,
            MdLineKind::Rule => RULE_H,
            _ => ROW_H,
        })
        .sum()
}

/// Widest row of a laid-out document.
pub(super) fn rows_width(rows: &[MdLine]) -> f32 {
    rows.iter()
        .map(|row| {
            let text: f32 = row.spans.iter().map(|s| measure(&s.text, s.style)).sum();
            match row.kind {
                MdLineKind::Bullet | MdLineKind::BulletMore => text + 14.0,
                _ => text,
            }
        })
        .fold(0.0_f32, f32::max)
}

/// Lay Markdown blocks out for a popup at most `max_width` wide.
pub(super) fn layout(
    blocks: &[crate::state::MdBlock],
    max_width: f32,
    max_rows: usize,
) -> Vec<MdLine> {
    layout_markdown(blocks, max_width, max_rows, &measure)
}

fn span_el(span: &MdSpan) -> El {
    let width = measure(&span.text, span.style);
    let size = Size::Fixed(width.ceil() + 1.0);
    match span.style {
        MdStyle::Code => El::mono(span.text.clone(), FS_SMALL, fg_text())
            .size(size, Size::Fixed(ROW_H - HAIRLINE))
            .fill(fg_u8(ALPHA_TINT))
            .radius(RADIUS_XS),
        MdStyle::Bold => El::text(span.text.clone(), FS_SMALL, fg_text())
            .semibold()
            .size(size, Size::Fixed(ROW_H)),
        MdStyle::Link => {
            El::text(span.text.clone(), FS_SMALL, t().accent).size(size, Size::Fixed(ROW_H))
        }
        MdStyle::Plain | MdStyle::Italic => {
            El::text(span.text.clone(), FS_SMALL, fg_text()).size(size, Size::Fixed(ROW_H))
        }
    }
}

/// One drawn row of a laid-out document.
pub(super) fn markdown_row(line: &MdLine) -> El {
    match line.kind {
        MdLineKind::Gap => row().size(Size::Grow(1.0), Size::Fixed(GAP_H)),
        MdLineKind::Rule => col()
            .size(Size::Grow(1.0), Size::Fixed(RULE_H))
            .padding(Edges::xy(0.0, SPACE_XS))
            .child(hairline(divider(), 1.0)),
        MdLineKind::Code => {
            let text = line.spans.first().map_or(String::new(), |s| s.text.clone());
            El::mono(text, FS_SMALL, fg_text()).size(Size::Grow(1.0), Size::Fixed(ROW_H))
        }
        MdLineKind::Heading => {
            let text: String = line.spans.iter().map(|s| s.text.as_str()).collect();
            El::text(text, FS_SMALL, fg_text())
                .semibold()
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        }
        MdLineKind::Text | MdLineKind::Bullet | MdLineKind::BulletMore => {
            let mut spans = row()
                .size(Size::Grow(1.0), Size::Fixed(ROW_H))
                .align(Align::Center);
            match line.kind {
                MdLineKind::Bullet => {
                    spans = spans.child(
                        El::text("\u{2022}", FS_SMALL, muted())
                            .size(Size::Fixed(14.0), Size::Fixed(ROW_H)),
                    );
                }
                MdLineKind::BulletMore => {
                    spans = spans.child(row().size(Size::Fixed(14.0), Size::Fixed(ROW_H)));
                }
                _ => {}
            }
            for span in &line.spans {
                spans = spans.child(span_el(span));
            }
            spans
        }
    }
}

/// The signature under the call being typed, above the caret: the label with the active
/// parameter bold, the parameter's documentation and the function's below.
pub(super) fn signature_popup(sig: &SignaturePopup, width: f32, x: f32, y: f32) -> El {
    let max_w = (width - 40.0).clamp(160.0, 560.0);
    let docs = layout(&sig.documentation, max_w - 16.0, 8);
    let label_w = mono_width(
        &format!("{}{}{}", sig.before, sig.active, sig.after),
        FS_SMALL,
    );
    let count_w = if sig.count > 1 { 40.0 } else { 0.0 };
    let w =
        (label_w.max(rows_width(&docs)) + count_w + 18.0).clamp(140.0, (width - 16.0).max(140.0));
    let docs_h = if docs.is_empty() {
        0.0
    } else {
        rows_height(&docs) + 4.0
    };
    let h = ROW_H + docs_h + 10.0;
    let mut label = row()
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .align(Align::Center)
        .child(El::mono(sig.before.clone(), FS_SMALL, muted()).size(
            Size::Fixed(mono_width(&sig.before, FS_SMALL).ceil() + 1.0),
            Size::Fixed(ROW_H),
        ));
    if !sig.active.is_empty() {
        label = label.child(
            El::mono(sig.active.clone(), FS_SMALL, fg_text())
                .fill(fg_u8(ALPHA_PRESSED))
                .radius(RADIUS_XS)
                .size(
                    Size::Fixed(mono_width(&sig.active, FS_SMALL).ceil() + 1.0),
                    Size::Fixed(ROW_H),
                ),
        );
    }
    label = label.child(El::mono(sig.after.clone(), FS_SMALL, muted()).size(
        Size::Fixed(mono_width(&sig.after, FS_SMALL).ceil() + 1.0),
        Size::Fixed(ROW_H),
    ));
    if sig.count > 1 {
        label = label.child(
            El::text(
                format!("  {}/{}", sig.index + 1, sig.count),
                FS_SMALL,
                muted(),
            )
            .size(Size::Fixed(count_w), Size::Fixed(ROW_H)),
        );
    }
    // Above the caret's row; below it when the row is at the top and there is no room.
    let above = if y - 22.0 - h >= 0.0 { y - 22.0 - h } else { y };
    let mut shell = popup_shell(w, h)
        .key("editor.signature")
        .role("tooltip")
        .label(tr("inspector.lsp.signature_help"))
        .absolute(x.min((width - w - 8.0).max(0.0)), above)
        .child(label);
    if !docs.is_empty() {
        shell = shell.child(hairline(divider(), 1.0));
        for line in &docs {
            shell = shell.child(markdown_row(line));
        }
    }
    shell
}

/// The list that references, outline, symbol search and code actions open.
pub(super) fn lsp_menu_popup(view: &LspMenuView, width: f32, x: f32, y: f32) -> El {
    let w = (width - 24.0).clamp(220.0, 520.0);
    let has_input = view.query.is_some();
    let rows = view.rows.len().max(usize::from(view.rows.is_empty()));
    let listed = rows + usize::from(has_input);
    let h = 2.0 * SPACE_XS + CONTROL_INNER + listed as f32 * MENU_ROW_H;
    let mut shell = popup_shell(w, h)
        .key("editor.lsp.menu")
        .role("listbox")
        .label(view.title.clone())
        .absolute(x.min((width - w - 8.0).max(0.0)), y)
        .padding(Edges::xy(SPACE_XS, SPACE_XS));
    shell = shell.child(
        El::text(view.title.clone(), FS_SMALL, muted())
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_INNER))
            .padding(Edges::xy(SPACE_XS, SPACE_2XS)),
    );
    if let Some(query) = &view.query {
        let shown = if query.is_empty() {
            tr("inspector.lsp.type_to_filter")
        } else {
            query.clone()
        };
        shell = shell.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(MENU_ROW_H))
                .padding(Edges::xy(SPACE_SM, 0.0))
                .align(Align::Center)
                .radius(RADIUS_XS)
                .border(fg_u8(ALPHA_TRACK), 1.0)
                .child(
                    El::mono(
                        fit_text(&shown, FS_SMALL, w - 32.0, true),
                        FS_SMALL,
                        if query.is_empty() { muted() } else { fg_text() },
                    )
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                ),
        );
    }
    if view.rows.is_empty() {
        let note = view
            .note
            .clone()
            .unwrap_or_else(|| tr("inspector.lsp.nothing"));
        return shell.child(
            El::text(note, FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(MENU_ROW_H))
                .padding(Edges::xy(SPACE_SM, SPACE_XS)),
        );
    }
    for item in &view.rows {
        let tag_w = if item.tag.is_empty() { 0.0 } else { 62.0 };
        let detail_w = (w * 0.36).min(170.0);
        let indent = item.indent as f32 * 10.0;
        let label_w = (w - 8.0 - 8.0 - tag_w - detail_w - indent - 12.0).max(40.0);
        let mut line = row()
            .size(Size::Grow(1.0), Size::Fixed(MENU_ROW_H))
            .radius(RADIUS_XS)
            .fill(if item.selected {
                fg_u8(ALPHA_TRACK)
            } else {
                Color::TRANSPARENT
            })
            .padding(Edges::xy(SPACE_XS, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center);
        if tag_w > 0.0 {
            line = line.child(
                El::mono(
                    fit_text(&item.tag, FS_CAPTION, tag_w, true),
                    FS_CAPTION,
                    muted(),
                )
                .size(Size::Fixed(tag_w - 6.0), Size::Fixed(LINE_H_SMALL)),
            );
        }
        line = line
            .child(row().size(Size::Fixed(indent), Size::Fixed(1.0)))
            .child(
                El::mono(
                    fit_text(&item.label, FS_SMALL, label_w, true),
                    FS_SMALL,
                    fg_text(),
                )
                .size(Size::Fixed(label_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(
                El::text(
                    fit_text(&item.detail, FS_SMALL, detail_w, false),
                    FS_SMALL,
                    muted(),
                )
                .size(Size::Fixed(detail_w), Size::Fixed(LINE_H_SMALL)),
            );
        shell = shell.child(line);
    }
    shell
}
