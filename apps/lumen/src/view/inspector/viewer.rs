//! Body of the inspector's file viewer: line rows with gutter and diagnostics, wrapped or plain, and the edit-mode body.

use crate::view::theme::ICON_MD;
use crate::view::theme::{
    ALPHA_DIM, ALPHA_FADED, ALPHA_GHOST, ALPHA_PRESSED, ALPHA_SECONDARY, RADIUS_CHIP, RADIUS_XXS,
};
use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use super::debug::{DEBUG_PANEL_H, debug_panel};
use crate::icons::{self, AppIcon};
use crate::state::{EditPrompt, PendingAction, PromptChoice};
use crate::theme_tokens::fg_u8;
use crate::view::chat::select::selection_fill;
use crate::view::i18n::{tr, tr_args};
use crate::view::inspector::viewer_editor::{
    completion_popup, editor_bar, editor_footer, editor_line_code, fold_placeholder, hover_popup,
    problems_panel, rule, severity_color, squiggle,
};
use crate::view::inspector::viewer_editor_lsp::{lsp_menu_popup, signature_popup};
use crate::view::inspector::viewer_markdown::viewer_markdown_preview;
use crate::view::inspector::viewer_table::{viewer_image_metadata, viewer_table_body};
use crate::view::inspector::viewer_tabs::{
    BREADCRUMB_H, TAB_STRIP_H, viewer_breadcrumb_row, viewer_split_body, viewer_symbol_picker,
    viewer_tab_strip,
};
use crate::view::prelude::*;
use crate::view::text::{
    file_lang, fit_text, format_bytes, mono_width, shorten, text_width_px, wrap_to_width,
};
use crate::view::theme::{
    ALPHA_HOVER, ALPHA_SOFT, FS_CAPTION, FS_LABEL, FS_SMALL, FS_TINY, LINE_H_SMALL, RADIUS_SM,
    RADIUS_XS, accent, dim, divider, edges, fg_text, muted, over, red, sidebar_surface, yellow,
};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{
    ScrollThumb, hairline, is_hovered, scroll_thumb, small_button, spacer, thumb_len,
};
use lumen_core::textfield::code::{
    is_long_line, long_line_rows, max_chars_for, wrap_code_line, wrap_code_line_count,
    wrap_code_line_count_with,
};
use lumen_i18n::Arg;

mod access;
mod banners;
mod code;
mod document;
mod image;
mod row_marks;
mod split;
mod svg;

use access::EditorText;
pub(in crate::view) use banners::viewer_prompt_and_body;
use code::debug_height;
pub(super) use code::viewer_code_body;
pub(in crate::view) use document::{
    FAILURE_H, document_error_text, document_image, failure_line, forget_document_images,
};
use image::viewer_image_body;
pub(super) use image::{
    IMAGE_BAR_H, IMAGE_TOOL_H, checker_image, image_tool, image_tool_icon, image_tool_row,
};
use row_marks::{RowGeom, editor_row_marks};
pub(super) use split::split_code_body;
#[cfg(test)]
pub(in crate::view) use svg::svg_raster_size;
use svg::svg_viewer_body;

pub(in crate::view) fn inspector_viewer_body(state: &State, width: f32, body_h: f32) -> El {
    // With files in the centre the shell's tab strip lists the buffers.
    let strip = if state.editor_in_centre() {
        None
    } else {
        viewer_tab_strip(state, width)
    };
    // With an edit prompt the banner sits directly under the header and the crumbs follow it.
    let crumbs = if state.edit_prompt().is_some() && state.inspector().viewer.is_some() {
        None
    } else {
        viewer_breadcrumb_row(state, width)
    };
    let split = state.split_editor_open() && width >= 300.0 && body_h >= 220.0;
    let overlay = viewer_symbol_picker(state, width, body_h);
    if strip.is_none() && crumbs.is_none() && !split && overlay.is_none() {
        let body = viewer_prompt_and_body(state, width, body_h);
        return editor_reveal_wrapped(state, body_h, body);
    }
    let mut remaining = body_h;
    let mut outer = col().size(Size::Grow(1.0), Size::Fixed(body_h)).gap(0.0);
    if let Some(strip) = strip {
        remaining -= TAB_STRIP_H;
        outer = outer.child(strip);
    }
    if let Some(crumbs) = crumbs {
        remaining -= BREADCRUMB_H;
        outer = outer.child(crumbs);
    }
    let inner_h = remaining.max(60.0);
    let content = if split {
        viewer_split_body(state, width, inner_h)
    } else {
        viewer_prompt_and_body(state, width, inner_h)
    };
    outer = outer.child(content);
    if let Some(overlay) = overlay {
        outer = outer.child(overlay);
    }
    editor_reveal_wrapped(state, body_h, outer)
}

/// Wrap the viewer body with the reveal tint, which plays for 1.2 s when a link leads to a
/// document that is on screen already.
fn editor_reveal_wrapped(state: &State, height: f32, body: El) -> El {
    let Some(serial) = state.editor_reveal_flash() else {
        return body;
    };
    let locate = crate::view::theme::locate();
    let fill = crate::view::theme::wash(locate, (255.0_f32 * 0.06).round() as u8);
    col()
        .size(Size::Grow(1.0), Size::Fixed(height))
        .child(body)
        .child(
            row()
                .key(format!("editor.reveal.{serial}"))
                .size(Size::Grow(1.0), Size::Fixed(height))
                .absolute(0.0, 0.0)
                .fill(fill)
                .flash(lumen_framework::Flash::editor_reveal()),
        )
}

fn viewer_body_inner(state: &State, width: f32, body_h: f32) -> El {
    let Some(viewer) = state.inspector().viewer else {
        return col().size(Size::Grow(1.0), Size::Fixed(body_h));
    };
    if state.note_split_active() {
        return super::notes::notes_split_body(state, width, body_h);
    }
    if let Some(png) = viewer.image_png.as_deref() {
        if let Some(image) = viewer_image_body(state, &viewer.path, png, width, body_h) {
            return image;
        }
        if let Some(info) = state.viewer_image_info() {
            let dims = info.dimensions();
            return viewer_image_metadata(
                info.format,
                dims.as_deref(),
                info.detail,
                viewer.size,
                width,
                body_h,
            );
        }
    }
    let lower_path = viewer.path.to_lowercase();
    if !state.inspector().edit_mode && state.document_is_held(&viewer.path) {
        return document::held_document(state, width, body_h);
    }
    if state.viewer_pdf_active() && !state.inspector().edit_mode {
        return super::viewer_pdf::viewer_pdf_body(state, width, body_h);
    }
    if state.viewer_media_active() && !state.inspector().edit_mode {
        return super::viewer_media::viewer_media_body(state, width, body_h);
    }
    // The picture of an SVG is drawn outside the app, so it stays for a large one.
    if lower_path.ends_with(".svg")
        && !viewer.is_binary
        && !state.inspector().edit_mode
        && let Some(body) = svg_viewer_body(state, &viewer.path, width, body_h)
    {
        return body;
    }
    // A rendered preview lays out the whole file: off for a large one.
    if state.large_file() {
        return if state.inspector().edit_mode && state.inspector().editor.is_some() {
            editor_body(state, width, body_h)
        } else {
            viewer_code_body(state, width, body_h)
        };
    }
    if state.inspector().viewer_preview
        && let Some((_, book)) = state.open_notebook()
    {
        return super::viewer_notebook::viewer_notebook_body(state, &book, width, body_h);
    }
    let notebook = state.viewer_notebook_lines();
    let markdown =
        notebook.is_some() || lower_path.ends_with(".md") || lower_path.ends_with(".markdown");
    if state.inspector().viewer_preview && markdown && !viewer.is_binary {
        return match notebook.as_deref() {
            Some(lines) => viewer_markdown_preview(state, lines, width, body_h),
            None => viewer_markdown_preview(state, &viewer.lines, width, body_h),
        };
    }
    if state.inspector().viewer_split_preview
        && !state.inspector().edit_mode
        && markdown
        && !viewer.is_binary
    {
        return match notebook.as_deref() {
            Some(lines) => viewer_split_preview_body(state, lines, width, body_h),
            None => viewer_split_preview_body(state, &viewer.lines, width, body_h),
        };
    }
    if state.viewer_table_active() {
        return viewer_table_body(state, width, body_h);
    }
    if state.inspector().edit_mode && state.inspector().editor.is_some() {
        return editor_body(state, width, body_h);
    }
    viewer_code_body(state, width, body_h)
}

/// Markdown split preview: source rows on the left, rendered page on the right.
fn viewer_split_preview_body(
    state: &State,
    lines: &lumen_core::textlines::TextLines,
    width: f32,
    body_h: f32,
) -> El {
    let left_w = ((width - 1.0) * 0.5).floor().max(120.0);
    let right_w = (width - left_w - 1.0).max(120.0);
    row()
        .key("viewer.split-preview")
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0)
        .clip()
        .child(
            col()
                .size(Size::Fixed(left_w), Size::Fixed(body_h))
                .clip()
                .child(viewer_code_body(state, left_w, body_h)),
        )
        .child(
            col()
                .size(Size::Fixed(1.0), Size::Fixed(body_h))
                .fill(divider()),
        )
        .child(
            col()
                .size(Size::Fixed(right_w), Size::Fixed(body_h))
                .clip()
                .child(super::viewer_markdown::shifted_preview(
                    left_w + 1.0,
                    || viewer_markdown_preview(state, lines, right_w, body_h),
                )),
        )
}

/// The editor: bar on top, text, problems list and footer below.
fn editor_body(state: &State, width: f32, body_h: f32) -> El {
    let footer = editor_footer(state, width);
    // Every block besides the text also draws a 1px rule.
    let rules = [
        state.editor_bar().is_some(),
        state.debug_panel_open(),
        state.problems_open(),
        state.editor_status_picker().is_some(),
        footer.is_some(),
    ]
    .into_iter()
    .filter(|shown| *shown)
    .count();
    let chrome = state.editor_chrome_height() + rules as f32;
    let mut body = col().size(Size::Fixed(width), Size::Fixed(body_h)).clip();
    if let Some(bar) = state.editor_bar() {
        body = body.child(editor_bar(state, &bar, width)).child(rule());
    }
    body = body.child(viewer_code_body(
        state,
        width,
        (body_h - chrome - debug_height(state)).max(40.0),
    ));
    if state.debug_panel_open() {
        body = body.child(rule()).child(debug_panel(state, width));
    }
    if state.problems_open() {
        body = body.child(rule()).child(problems_panel(state, width));
    }
    if state.editor_status_picker().is_some() {
        body = body
            .child(rule())
            .child(super::viewer_editor::editor_status_picker_bar(state, width));
    }
    if let Some(footer) = footer {
        body = body.child(rule()).child(footer);
    }
    body
}
