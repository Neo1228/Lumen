//! A Jupyter notebook as a page of cells: rendered Markdown, highlighted code, the outputs
//! (text, errors and pictures), and the buttons that run a cell or open it in the editor.

use crate::view::widgets::fitted_line;
use std::cell::RefCell;
use std::sync::Arc;

use lumen_editor::notebook::{Cell, CellKind, Notebook, Output};
use lumen_framework::Image;
use lumen_state::view_jobs::LoadCache;

use crate::markdown::Block;
use crate::view::chat::blocks::build_markdown_items;
use crate::view::chat::code_block::quiet_headers;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{FS_SMALL, RADIUS_XS, SPACE_SM, SPACE_XS, divider, fg_body, muted, red};
use crate::view::widgets::controls::{Button, ButtonSize, ButtonSpec, ButtonVariant};
use crate::view::widgets::{is_hovered, small_button};
use lumen_i18n::Arg;
use crate::view::theme::{FS_EMPHASIS, LINE_H_SMALL, SPACE_2XL, SPACE_LG};
use crate::view::theme::{CONTROL_COMPACT, CONTROL_LARGE};
use crate::view::theme::LINE_H_BODY;

const PAD: f32 = SPACE_2XL;
const TOOLBAR_H: f32 = CONTROL_LARGE;
const HEAD_H: f32 = CONTROL_COMPACT;
const CELL_GAP: f32 = SPACE_LG;
const BODY_SIZE: f32 = FS_EMPHASIS;
const HEADING_SIZE: f32 = FS_EMPHASIS;
const HEADING_LINE_H: f32 = LINE_H_BODY;
/// Longest reading column.
const MEASURE: f32 = 860.0;
/// Cells drawn; a longer notebook says so and is edited as text.
const MAX_CELLS: usize = 300;
/// Lines of one text output drawn.
const MAX_OUTPUT_LINES: usize = 200;

thread_local! {
    static PICTURES: RefCell<LoadCache<u64, Option<Arc<Image>>>> =
        const { RefCell::new(LoadCache::new(64)) };
}

fn picture(mime: &str, data: &str) -> Option<Arc<Image>> {
    let key = lumen_editor::editor::content_hash(data);
    let key = u64::from_str_radix(&key, 16).unwrap_or_default();
    let jpeg = mime == "image/jpeg";
    PICTURES.with(|cache| {
        let data = data.to_owned();
        cache.borrow_mut().get(key, move || {
            let bytes = lumen_state::notebook_image_bytes(&data)?;
            let decoded = if jpeg {
                lumen_editor::image_decode::decode_jpeg(&bytes).ok()?
            } else {
                lumen_editor::image_decode::decode_png(&bytes).ok()?
            };
            Image::new(decoded.width, decoded.height, decoded.rgba)
        })
    })
}

fn button(state: &State, label: &str, key: &str) -> (El, f32) {
    let width = (text_width_px(label, FS_SMALL, true).ceil() + 18.0).max(48.0);
    (small_button(state, label, key, width), width)
}

fn line(text: &str, color: Color, width: f32) -> El {
    fitted_line(text, FS_SMALL, color, width, LINE_H_SMALL)
}

fn clipped(text: &str) -> String {
    let mut lines = text.trim_end_matches('\n').lines();
    let mut out: Vec<&str> = lines.by_ref().take(MAX_OUTPUT_LINES).collect();
    if lines.next().is_some() {
        out.push("…");
    }
    out.join("\n")
}

/// A notebook heading, wrapped to the page.
fn heading(text: &str, width: f32) -> Vec<(f32, El)> {
    wrap_to_width(text, HEADING_SIZE, width, true)
        .into_iter()
        .map(|line| {
            let el = El::text(line, HEADING_SIZE, fg_body())
                .semibold()
                .size(Size::Fixed(width), Size::Fixed(HEADING_LINE_H));
            (HEADING_LINE_H, el)
        })
        .collect()
}

fn code(state: &State, language: &str, source: &str, width: f32) -> Vec<(f32, El)> {
    let blocks = [Block::Code {
        lang: language.to_owned(),
        source: source.to_owned(),
    }];
    quiet_headers(|| build_markdown_items(state, &blocks, width, BODY_SIZE, fg_body()))
}

fn output_items(state: &State, output: &Output, width: f32) -> Vec<(f32, El)> {
    match output {
        Output::Text(text) => code(state, "text", &clipped(text), width),
        Output::Error(text) => {
            let head = text.lines().next().unwrap_or_default();
            let mut items = vec![(18.0, line(head, red(), width))];
            items.extend(code(state, "text", &clipped(text), width));
            items
        }
        Output::Image { mime, data } => match picture(mime, data) {
            Some(image) => {
                let (w, h) = (image.width() as f32, image.height() as f32);
                let scale = (width / w.max(1.0)).min(1.0);
                let (w, h) = ((w * scale).max(1.0), (h * scale).max(1.0));
                vec![(h, El::image(image).size(Size::Fixed(w), Size::Fixed(h)))]
            }
            // Still decoding, or a picture that cannot be read.
            None => vec![(
                LINE_H_BODY,
                line(
                    &tr_args(
                        "editor_files.notebook.output_hidden",
                        &[("kind", Arg::Str(mime))],
                    ),
                    muted(),
                    width,
                ),
            )],
        },
        Output::Other(mime) => vec![(
            LINE_H_BODY,
            line(
                &tr_args(
                    "editor_files.notebook.output_hidden",
                    &[("kind", Arg::Str(mime))],
                ),
                muted(),
                width,
            ),
        )],
    }
}

fn head(state: &State, index: usize, cell: &Cell, running: bool, width: f32) -> El {
    let kind = match cell.kind {
        CellKind::Code => {
            let count = if running {
                "*".to_owned()
            } else {
                cell.count.map_or_else(|| " ".to_owned(), |n| n.to_string())
            };
            format!("{} [{count}]", tr("editor_files.notebook.code"))
        }
        CellKind::Markdown => tr("editor_files.notebook.markdown"),
        CellKind::Raw => tr("editor_files.notebook.raw"),
    };
    let cell_key = format!("notebook.cell.{index}");
    let run_key = format!("notebook.run.{index}");
    let edit_key = format!("notebook.edit.{index}");
    // Run is the cell's one standing control. Edit shows while the pointer or the keyboard is
    // on this header; it keeps its place in the Tab order and for screen readers meanwhile.
    let reveal = [&cell_key, &run_key, &edit_key]
        .iter()
        .any(|key| is_hovered(state, key))
        || state
            .keyboard_focused_key()
            .is_some_and(|key| key == run_key || key == edit_key);
    let mut buttons = Vec::new();
    let edit_label = tr("editor_files.notebook.edit");
    let edit_w = (text_width_px(&edit_label, FS_SMALL, true).ceil() + 18.0).max(48.0);
    let mut edit = ButtonSpec::new(&edit_key, &edit_label)
        .variant(ButtonVariant::Text)
        .size(ButtonSize::Sm24)
        .width(edit_w);
    if !reveal {
        edit = edit.ink(Color::TRANSPARENT);
    }
    buttons.push((
        Button::new(edit)
            .on_press(move |s: &mut State| s.notebook_edit_cell(index))
            .build(state),
        edit_w,
    ));
    // Run comes last: the standing control ends on the cell's right edge, not beside the gap
    // Edit keeps while it is not shown.
    if cell.kind == CellKind::Code {
        let (el, w) = button(state, &tr("editor_files.notebook.run"), &run_key);
        buttons.push((
            el.on_press(move |s: &mut State| s.notebook_run(Some(index))),
            w,
        ));
    }
    let taken: f32 = buttons.iter().map(|(_, w)| w + 4.0).sum();
    let mut out = row()
        .key(cell_key)
        .size(Size::Fixed(width), Size::Fixed(HEAD_H))
        .gap(SPACE_XS)
        .align(Align::Center)
        .child(El::text(kind, FS_SMALL, muted()).size(
            Size::Fixed((width - taken - 4.0).max(40.0)),
            Size::Fixed(LINE_H_SMALL),
        ));
    for (el, _) in buttons {
        out = out.child(el);
    }
    out
}

fn toolbar(state: &State, book: &Notebook, width: f32) -> El {
    let mut row_el = row()
        .size(Size::Fixed(width), Size::Fixed(TOOLBAR_H))
        .padding(crate::view::theme::edges(PAD, SPACE_XS, PAD, SPACE_XS))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(
            El::text(book.kernel.clone(), FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    let (run, _) = button(
        state,
        &tr("editor_files.notebook.run_all"),
        "notebook.run_all",
    );
    row_el = row_el.child(run.on_press(|s: &mut State| s.notebook_run(None)));
    if state.notebook_has_kernel() {
        let (stop, _) = button(state, &tr("editor_files.notebook.stop"), "notebook.stop");
        row_el = row_el.child(stop.on_press(State::notebook_stop_kernel));
    }
    row_el
}

/// The notebook page, scrolled by `viewer_scroll`.
pub(super) fn viewer_notebook_body(state: &State, book: &Notebook, width: f32, body_h: f32) -> El {
    let content_w = (width - PAD * 2.0).clamp(120.0, MEASURE);
    let running = state.notebook_running_cells();
    let view_h = (body_h - TOOLBAR_H - 1.0).max(40.0);
    let mut items: Vec<(f32, El)> = Vec::new();
    for (index, cell) in book.cells.iter().take(MAX_CELLS).enumerate() {
        items.push((
            HEAD_H,
            head(state, index, cell, running.contains(&index), content_w),
        ));
        match cell.kind {
            CellKind::Markdown => {
                for block in crate::markdown::parse_blocks(&cell.source) {
                    match &block {
                        Block::Heading { text, .. } => items.extend(heading(text, content_w)),
                        _ => items.extend(build_markdown_items(
                            state,
                            std::slice::from_ref(&block),
                            content_w,
                            BODY_SIZE,
                            fg_body(),
                        )),
                    }
                }
            }
            CellKind::Code => {
                items.extend(code(state, &book.language, &cell.source, content_w));
                for output in &cell.outputs {
                    items.extend(output_items(state, output, content_w));
                }
            }
            CellKind::Raw => items.extend(code(state, "text", &cell.source, content_w)),
        }
        items.push((
            CELL_GAP,
            row().size(Size::Fixed(content_w), Size::Fixed(CELL_GAP)),
        ));
    }
    let total_h = PAD + items.iter().map(|(h, _)| h).sum::<f32>() + PAD;
    if let Some(viewer) = state.inspector().viewer {
        state.report_viewer_extent(&viewer.path, total_h, view_h);
    }
    let scroll = state
        .scroll()
        .viewer_scroll
        .clamp(0.0, (total_h - view_h).max(0.0));
    let mut page = col()
        .key("notebook.page")
        .size(Size::Fixed(content_w), Size::Fixed(view_h))
        .gap(0.0)
        .clip();
    let mut top = PAD - scroll;
    for (h, el) in items {
        if top + h > 0.0 && top < view_h {
            page = page.child(
                row()
                    .size(Size::Fixed(content_w), Size::Fixed(h))
                    .absolute(0.0, top)
                    .child(el),
            );
        }
        top += h;
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(body_h))
        .gap(0.0)
        .clip()
        .child(toolbar(state, book, width))
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(1.0))
                .fill(divider()),
        )
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(view_h))
                .radius(RADIUS_XS)
                .padding(crate::view::theme::edges(
                    ((width - content_w) / 2.0).max(0.0),
                    0.0,
                    0.0,
                    0.0,
                ))
                .child(page),
        )
}
