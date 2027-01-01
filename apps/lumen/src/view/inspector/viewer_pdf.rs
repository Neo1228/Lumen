//! PDF viewer: one drawn page with page navigation, zoom and fit modes, an optional strip of
//! page thumbnails and an information bar. A document that cannot be opened shows why, with a
//! button for the default application.
use crate::view::theme::{
    ALPHA_EDGE, ALPHA_FAINT, ALPHA_GHOST, ALPHA_ROW_HOVER, CONTROL_COMPACT, FS_CAPTION, FS_SMALL,
    LINE_H_SMALL, RADIUS_XS, SPACE_LG, SPACE_MD, SPACE_XS, accent, divider, fg_text, muted,
    sidebar_surface,
};

use super::viewer::{
    FAILURE_H, IMAGE_BAR_H, IMAGE_TOOL_H, document_error_text, document_image, failure_line,
    image_tool, image_tool_icon, image_tool_row,
};
use crate::icons::{self, AppIcon};
use crate::state::{DocumentError, PdfZoom};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_bytes};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{hairline, small_button, spacer};
use lumen_i18n::Arg;

/// Width of the thumbnail strip (tile 76px + 8px padding on both sides).
const THUMB_STRIP_W: f32 = 92.0;
const THUMB_W: f32 = 72.0;
/// Height of one thumbnail tile: the page image box plus its number.
const THUMB_TILE_H: f32 = 112.0;
fn percent_label(zoom: PdfZoom) -> String {
    match zoom {
        PdfZoom::FitWidth => tr("inspector.pdf.fit_width"),
        PdfZoom::FitPage => tr("inspector.pdf.fit_page"),
        PdfZoom::Percent(percent) => format!("{percent}%"),
    }
}

/// The PDF viewer body.
pub(in crate::view) fn viewer_pdf_body(state: &State, width: f32, body_h: f32) -> El {
    let (Some(pdf), Some(viewer)) = (state.viewer_pdf(), state.inspector().viewer) else {
        return col().size(Size::Grow(1.0), Size::Fixed(body_h));
    };
    let path = viewer.path.clone();
    let name = path.rsplit('/').next().unwrap_or(path.as_str()).to_owned();
    if let Some(error) = pdf.error {
        return pdf_fallback_card(state, error, &name, viewer.size, width, body_h);
    }
    let pages = pdf.pages.unwrap_or(1);
    let tool_h = IMAGE_TOOL_H + 1.0;
    let bar_h = IMAGE_BAR_H + 1.0;
    let narrow = width < 420.0;

    // Toolbar row 1: navigation.
    let page = pdf.page.min(pages).max(1);
    let counter = tr_args(
        "inspector.pdf.page_of",
        &[("page", Arg::Usize(page)), ("pages", Arg::Usize(pages))],
    );
    let counter_w = crate::view::text::text_width_px(&counter, FS_SMALL, false) + 12.0;
    let nav = vec![
        image_tool(
            tr("inspector.pdf.thumbnails"),
            "viewer.pdf.thumbs",
            pdf.thumbs,
        )
        .on_press(|s: &mut State| s.pdf_toggle_thumbs()),
        image_tool_icon(
            icons::svg(AppIcon::ChevronLeft),
            &tr("inspector.pdf.previous"),
            "viewer.pdf.prev",
        )
        .on_press(|s: &mut State| s.pdf_prev()),
        El::text(counter, FS_SMALL, fg_text())
            .key("viewer.pdf.counter")
            .medium()
            .size(Size::Fixed(counter_w), Size::Fixed(LINE_H_SMALL)),
        image_tool_icon(
            icons::svg(AppIcon::ChevronRight),
            &tr("inspector.pdf.next"),
            "viewer.pdf.next",
        )
        .on_press(|s: &mut State| s.pdf_next()),
    ];
    let zoom = pdf.zoom;
    let zooms = vec![
        image_tool(
            tr("inspector.pdf.fit_width"),
            "viewer.pdf.fit_width",
            zoom == PdfZoom::FitWidth,
        )
        .on_press(|s: &mut State| s.pdf_zoom_fit_width()),
        image_tool(
            tr("inspector.pdf.fit_page"),
            "viewer.pdf.fit_page",
            zoom == PdfZoom::FitPage,
        )
        .on_press(|s: &mut State| s.pdf_zoom_fit_page()),
        image_tool_icon(
            icons::svg(AppIcon::Minus),
            &tr("inspector.pdf.zoom_out"),
            "viewer.pdf.zoom_out",
        )
        .on_press(|s: &mut State| s.pdf_zoom_out()),
        image_tool_icon(
            icons::svg(AppIcon::Plus),
            &tr("inspector.pdf.zoom_in"),
            "viewer.pdf.zoom_in",
        )
        .on_press(|s: &mut State| s.pdf_zoom_in()),
    ];
    let sum = |items: &[El]| -> f32 {
        items
            .iter()
            .map(|el| match el.style.width {
                Size::Fixed(w) => w + 4.0,
                _ => 30.0,
            })
            .sum()
    };
    let zoom_sum = sum(&zooms);
    let external = tr("inspector.pdf.open_external");
    let external_w = crate::view::text::text_width_px(&external, FS_SMALL, true) + 16.0;
    // One toolbar when navigation, zoom and the external button fit side by side.
    let one_row = sum(&nav) + zoom_sum + external_w + 40.0 <= width;
    let ext_budget = if one_row {
        external_w
    } else {
        (width - 16.0 - zoom_sum - 36.0).max(26.0)
    };
    let ext_label = fit_text(&external, FS_SMALL, ext_budget, true);
    let mut tools = Vec::new();
    let mut zoom_row = if one_row {
        let mut joined = nav;
        joined.push(row().size(Size::Fixed(12.0), Size::Fixed(1.0)));
        joined.extend(zooms);
        joined
    } else {
        tools.push(image_tool_row(state, "viewer.pdf.nav", nav));
        zooms
    };
    zoom_row.push(spacer());
    zoom_row.push(
        image_tool(ext_label, "viewer.pdf.external", false).on_press(|s: &mut State| {
            s.pdf_open_external();
        }),
    );
    tools.push(image_tool_row(state, "viewer.pdf.zoom", zoom_row));
    let content_h = (body_h - tool_h * tools.len() as f32 - bar_h).max(60.0);

    let thumbs_w = if pdf.thumbs && !narrow {
        THUMB_STRIP_W
    } else {
        0.0
    };
    let canvas_w = (width - thumbs_w - if thumbs_w > 0.0 { 1.0 } else { 0.0 }).max(80.0);
    let canvas = pdf_canvas(state, &pdf, &path, page, canvas_w, content_h);
    let mut middle = row()
        .key("viewer.pdf.content")
        .size(Size::Grow(1.0), Size::Fixed(content_h))
        .gap(0.0);
    if thumbs_w > 0.0 {
        middle = middle
            .child(thumb_strip(state, page, pages, content_h))
            .child(
                col()
                    .size(Size::Fixed(1.0), Size::Fixed(content_h))
                    .fill(divider()),
            );
    }
    middle = middle.child(canvas);

    // Information bar.
    let mut meta = tr_args(
        "a11y_i18n.plural.inspector.pdf.meta",
        &[
            ("pages", Arg::Usize(pages)),
            ("size", Arg::Str(&format_bytes(viewer.size))),
        ],
    );
    if let Some(version) = &pdf.version {
        meta.push_str(&format!(" · PDF {version}"));
    }
    meta.push_str(&format!(" · {}", percent_label(zoom)));
    let name_w = ((width - 200.0) * 0.5).clamp(48.0, 220.0);
    let title = pdf.title.unwrap_or(name);
    let meta_w = (width - name_w - 48.0).max(60.0);
    let mut body = col()
        .key("viewer.pdf")
        .role("group")
        .label(tr("inspector.pdf.viewer"))
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0);
    for tool_row in tools {
        body = body.child(tool_row).child(hairline(divider(), 1.0));
    }
    body.child(middle).child(hairline(divider(), 1.0)).child(
        row()
            .key("viewer.pdf.bar")
            .size(Size::Grow(1.0), Size::Fixed(IMAGE_BAR_H))
            .padding(Edges::xy(SPACE_LG, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(
                El::text(
                    fit_text(&title, FS_CAPTION, name_w, false),
                    FS_CAPTION,
                    fg_text(),
                )
                .key("viewer.pdf.name")
                .medium()
                .size(Size::Fixed(name_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(spacer())
            .child(
                El::text(
                    fit_text(&meta, FS_CAPTION, meta_w, false),
                    FS_CAPTION,
                    muted(),
                )
                .key("viewer.pdf.details")
                .size(Size::Fixed(meta_w), Size::Fixed(LINE_H_SMALL)),
            ),
    )
}

/// The page area: the page, and under it why it could not be drawn at the size asked for.
fn pdf_canvas(
    state: &State,
    pdf: &crate::state::PdfSnapshot,
    path: &str,
    page: usize,
    width: f32,
    height: f32,
) -> El {
    let failure = pdf
        .page_error
        .filter(|_| state.pdf_page_any(page).is_some())
        .map(|error| failure_line(&page_error_text(page, error), width));
    let Some(failure) = failure else {
        return pdf_page_box(state, pdf, path, page, width, height);
    };
    let page_h = (height - FAILURE_H).max(40.0);
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(pdf_page_box(state, pdf, path, page, width, page_h))
        .child(failure)
}

fn page_error_text(page: usize, error: DocumentError) -> String {
    tr_args(
        "viewer.document.page",
        &[
            ("page", Arg::Usize(page)),
            ("reason", Arg::Str(&document_error_text(error))),
        ],
    )
}

/// The page picture, scaled by the zoom mode, over a neutral paper backdrop.
fn pdf_page_box(
    state: &State,
    pdf: &crate::state::PdfSnapshot,
    path: &str,
    page: usize,
    width: f32,
    height: f32,
) -> El {
    state.pdf_note_canvas(width - 24.0, height - 24.0);
    let shown = state
        .pdf_page(page, state.pdf_size())
        .or_else(|| state.pdf_page_any(page));
    let mut canvas = col()
        .key("viewer.pdf.canvas")
        .role("img")
        .label(tr_args(
            "inspector.pdf.page_label",
            &[("page", Arg::Usize(page))],
        ))
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(fg_u8(ALPHA_ROW_HOVER))
        .clip();
    let image =
        shown.and_then(|drawn| document_image(&drawn.bitmap).map(|image| (image, drawn.dpi)));
    let Some((image, used)) = image else {
        let message = match pdf.page_error {
            Some(error) => page_error_text(page, error),
            None if pdf.pages.is_none() => tr("inspector.pdf.reading"),
            None => tr_args("inspector.pdf.rendering", &[("page", Arg::Usize(page))]),
        };
        return canvas.center().child(
            El::text(
                fit_text(&message, FS_SMALL, (width - 32.0).max(60.0), false),
                FS_SMALL,
                muted(),
            )
            .key("viewer.pdf.status")
            .fit_content(),
        );
    };
    let (pw, ph) = (image.width() as f32, image.height() as f32);
    let avail_w = (width - 24.0).max(40.0);
    let avail_h = (height - 24.0).max(40.0);
    let natural = 72.0 / used.max(1) as f32;
    let scale = match pdf.zoom {
        PdfZoom::FitWidth => avail_w / pw.max(1.0),
        PdfZoom::FitPage => (avail_w / pw.max(1.0)).min(avail_h / ph.max(1.0)),
        PdfZoom::Percent(percent) => natural * f32::from(percent) / 100.0,
    };
    state.pdf_note_percent(scale / natural * 100.0);
    let (w, h) = ((pw * scale).max(1.0), (ph * scale).max(1.0));
    let max_scroll = (h + 24.0 - height).max(0.0);
    state.report_viewer_extent(path, h + 24.0, height);
    let scroll = if state.pdf_bottom_pending() {
        max_scroll
    } else {
        state.scroll().viewer_scroll.clamp(0.0, max_scroll)
    };
    let x = ((width - w) * 0.5).max(0.0);
    let y = if h + 24.0 <= height {
        (height - h) * 0.5
    } else {
        12.0 - scroll
    };
    canvas = canvas.child(
        El::image(image)
            .key("viewer.pdf.page")
            .absolute(x, y)
            .size(Size::Fixed(w), Size::Fixed(h))
            .radius(RADIUS_XS),
    );
    canvas
}

/// Thumbnails around the current page; clicking one goes to it.
fn thumb_strip(state: &State, page: usize, pages: usize, height: f32) -> El {
    let per = (((height - 8.0) / THUMB_TILE_H).floor() as usize).max(1);
    state.report_pdf_thumbs_visible(per);
    let first = state.pdf_first_thumb();
    let mut strip = col()
        .key("viewer.pdf.strip")
        .role("list")
        .label(tr("inspector.pdf.thumbnails"))
        .size(Size::Fixed(THUMB_STRIP_W), Size::Fixed(height))
        .padding(Edges::xy(SPACE_MD, SPACE_XS))
        .gap(0.0)
        .clip();
    for number in (first + 1)..=(first + per).min(pages) {
        let current = number == page;
        let mut tile_box = col()
            .size(Size::Fixed(THUMB_W), Size::Fixed(THUMB_TILE_H - 24.0))
            .center()
            .fill(fg_u8(ALPHA_FAINT))
            .border(
                if current { accent() } else { fg_u8(ALPHA_EDGE) },
                if current { 2.0 } else { 1.0 },
            )
            .radius(RADIUS_XS)
            .clip();
        if let Some(drawn) = state.pdf_thumb(number)
            && let Some(image) = document_image(&drawn.bitmap)
        {
            let scale = ((THUMB_W - 4.0) / image.width() as f32)
                .min((THUMB_TILE_H - 28.0) / image.height() as f32);
            tile_box = tile_box.child(El::image(std::sync::Arc::clone(&image)).size(
                Size::Fixed(image.width() as f32 * scale),
                Size::Fixed(image.height() as f32 * scale),
            ));
        }
        strip = strip.child(
            crate::view::widgets::press::Pressable::new(
                format!("viewer.pdf.thumb.{number}"),
                tr_args("inspector.pdf.page_label", &[("page", Arg::Usize(number))]),
            )
            .build(
                col()
                    .checked(current)
                    .size(Size::Fixed(THUMB_W), Size::Fixed(THUMB_TILE_H))
                    .gap(SPACE_XS)
                    .align(Align::Center)
                    .child(tile_box)
                    .child(
                        row()
                            .size(Size::Fixed(THUMB_W), Size::Fixed(LINE_H_SMALL))
                            .center()
                            .child(
                                El::text(
                                    number.to_string(),
                                    FS_SMALL,
                                    if current { fg_text() } else { muted() },
                                )
                                .fit_content(),
                            ),
                    ),
                move |s: &mut State| s.pdf_goto(number),
            )
            .hover_wash(state),
        );
    }
    strip
}

/// Card for a PDF that cannot be opened: why, and the way out.
fn pdf_fallback_card(
    state: &State,
    error: DocumentError,
    name: &str,
    size: u64,
    width: f32,
    body_h: f32,
) -> El {
    let card_w = (width - 32.0).clamp(160.0, 380.0);
    let details = format_bytes(size);
    let title = name.to_owned();
    let hint_lines = crate::view::text::wrap_to_width(
        &document_error_text(error),
        FS_SMALL,
        card_w - 28.0,
        false,
    );
    let hint_h = 16.0 * hint_lines.len() as f32;
    let mut hint = col()
        .key("viewer.pdf.hint")
        .size(Size::Grow(1.0), Size::Fixed(hint_h));
    for line in hint_lines {
        hint = hint.child(
            El::text(line, FS_SMALL, muted()).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        );
    }
    let card = col()
        .key("viewer.pdf.card")
        .role("group")
        .label(tr("inspector.pdf.viewer"))
        .size(
            Size::Fixed(card_w),
            Size::Fixed(
                2.0 * SPACE_LG + 2.0 * LINE_H_SMALL + hint_h + CONTROL_COMPACT + 3.0 * SPACE_XS,
            ),
        )
        .fill(sidebar_surface())
        .border(divider(), 1.0)
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_LG, SPACE_LG))
        .gap(SPACE_XS)
        .child(
            El::text(
                fit_text(&title, FS_SMALL, card_w - 28.0, false),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            El::text(
                fit_text(&details, FS_SMALL, card_w - 28.0, false),
                FS_SMALL,
                accent(),
            )
            .key("viewer.pdf.dims")
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(hint)
        .child(
            small_button(
                state,
                &tr("inspector.pdf.open_external"),
                "viewer.pdf.external",
                (card_w - 28.0).min(200.0).max(
                    crate::view::text::text_width_px(
                        &tr("inspector.pdf.open_external"),
                        FS_SMALL,
                        true,
                    ) + 24.0,
                ),
            )
            .border(fg_u8(ALPHA_GHOST), 1.0)
            .on_press(|s: &mut State| {
                s.pdf_open_external();
            }),
        );
    row()
        .key("viewer.pdf.fallback")
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .center()
        .child(card)
}
