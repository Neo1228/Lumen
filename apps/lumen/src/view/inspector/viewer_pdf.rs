//! PDF viewer: one rendered page with page navigation, zoom and fit modes, an optional strip of
//! page thumbnails and an information bar. Pages come from an installed renderer; without one
//! the viewer shows the document's metadata and a button for the default viewer.

use crate::theme_tokens::SPACE_XL_PLUS;
use crate::view::theme::ALPHA_ROW_HOVER;
use crate::view::theme::{
    ALPHA_EDGE, ALPHA_FAINT, ALPHA_GHOST, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
};
use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use super::viewer::{IMAGE_BAR_H, IMAGE_TOOL_H, image_tool, image_tool_icon, image_tool_row};
use crate::icons::{self, AppIcon};
use crate::state::PdfZoom;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, format_bytes};
use crate::view::theme::{
    FS_CAPTION, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_XS, accent, divider, fg_text, muted,
    sidebar_surface,
};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::{hairline, small_button, spacer};
use lumen_i18n::Arg;

/// Width of the thumbnail strip (tile 76px + 8px padding on both sides).
const THUMB_STRIP_W: f32 = 92.0;
const THUMB_W: f32 = 72.0;
/// Height of one thumbnail tile: the page image box plus its number.
const THUMB_TILE_H: f32 = 112.0;
/// Decoded pages kept for repaints (path, page, dpi).
const IMAGE_CACHE: usize = 6;

type PageKey = (String, usize, u32);

thread_local! {
    static PAGES: RefCell<Vec<(PageKey, Arc<Image>)>> = const { RefCell::new(Vec::new()) };
}

/// Decode PNG bytes into a GPU image, cached by (file, page, dpi).
fn page_image(path: &str, page: usize, dpi: u32, png: &[u8]) -> Option<Arc<Image>> {
    let key: PageKey = (path.to_owned(), page, dpi);
    if let Some(image) = PAGES.with(|cache| {
        cache
            .borrow()
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, image)| Arc::clone(image))
    }) {
        return Some(image);
    }
    let decoded = lumen_editor::image_decode::decode_png(png).ok()?;
    let image = Image::new(decoded.width, decoded.height, decoded.rgba)?;
    PAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.push((key, Arc::clone(&image)));
        while cache.len() > IMAGE_CACHE {
            cache.remove(0);
        }
    });
    Some(image)
}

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
    if !pdf.renderer_available {
        return pdf_fallback_card(state, &pdf, &name, viewer.size, width, body_h);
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
            .size(Size::Fixed(counter_w), Size::Fixed(16.0)),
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
            .child(thumb_strip(
                state,
                &path,
                page,
                pages,
                content_h,
                pdf.thumb_top,
            ))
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
            .padding(Edges::xy(SPACE_XL, 0.0))
            .gap(SPACE_MD)
            .align(Align::Center)
            .child(
                El::text(fit_text(&title, FS_TINY, name_w, false), FS_TINY, fg_text())
                    .key("viewer.pdf.name")
                    .medium()
                    .size(Size::Fixed(name_w), Size::Fixed(16.0)),
            )
            .child(spacer())
            .child(
                El::text(fit_text(&meta, FS_TINY, meta_w, false), FS_TINY, muted())
                    .key("viewer.pdf.details")
                    .size(Size::Fixed(meta_w), Size::Fixed(16.0)),
            ),
    )
}

/// The page picture, scaled by the zoom mode, over a neutral paper backdrop.
fn pdf_canvas(
    state: &State,
    pdf: &crate::state::PdfSnapshot,
    path: &str,
    page: usize,
    width: f32,
    height: f32,
) -> El {
    let dpi = state.pdf_dpi();
    let exact = state.pdf_page_png(page, dpi).map(|png| (png, dpi));
    let shown = exact.or_else(|| state.pdf_page_any(page));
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
    let image = shown
        .as_ref()
        .and_then(|(png, used)| page_image(path, page, *used, png).map(|image| (image, *used)));
    let Some((image, used)) = image else {
        let message = match &pdf.error {
            Some(error) => tr_args("inspector.pdf.render_failed", &[("error", Arg::Str(error))]),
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
fn thumb_strip(
    state: &State,
    path: &str,
    page: usize,
    pages: usize,
    height: f32,
    thumb_top: usize,
) -> El {
    let per = (((height - 8.0) / THUMB_TILE_H).floor() as usize).max(1);
    state.report_pdf_thumbs_visible(per);
    let first = thumb_top.min(pages.saturating_sub(per));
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
        if let Some(png) = state.pdf_thumb_png(number)
            && let Some(image) = page_image(path, number, 24, &png)
        {
            let scale = ((THUMB_W - 4.0) / image.width() as f32)
                .min((THUMB_TILE_H - 28.0) / image.height() as f32);
            tile_box = tile_box.child(El::image(Arc::clone(&image)).size(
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
                            .size(Size::Fixed(THUMB_W), Size::Fixed(16.0))
                            .center()
                            .child(
                                El::text(
                                    number.to_string(),
                                    FS_CAPTION,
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

/// Metadata card for a PDF no installed tool can render.
fn pdf_fallback_card(
    state: &State,
    pdf: &crate::state::PdfSnapshot,
    name: &str,
    size: u64,
    width: f32,
    body_h: f32,
) -> El {
    let card_w = (width - 32.0).clamp(160.0, 380.0);
    let pages = pdf.pages.map_or_else(
        || tr("inspector.pdf.reading"),
        |pages| {
            tr_args(
                "a11y_i18n.plural.inspector.pdf.pages",
                &[("pages", Arg::Usize(pages))],
            )
        },
    );
    let mut details = format!("{pages} · {}", format_bytes(size));
    if let Some(version) = &pdf.version {
        details.push_str(&format!(" · PDF {version}"));
    }
    if pdf.encrypted {
        details.push_str(&format!(" · {}", tr("inspector.pdf.encrypted")));
    }
    let title = pdf.title.clone().unwrap_or_else(|| name.to_owned());
    let hint_lines = crate::view::text::wrap_to_width(
        &tr("inspector.pdf.no_renderer"),
        FS_CAPTION,
        card_w - 28.0,
        false,
    );
    let hint_h = 16.0 * hint_lines.len() as f32;
    let mut hint = col()
        .key("viewer.pdf.hint")
        .size(Size::Grow(1.0), Size::Fixed(hint_h));
    for line in hint_lines {
        hint = hint
            .child(El::text(line, FS_CAPTION, muted()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    let card = col()
        .key("viewer.pdf.card")
        .role("group")
        .label(tr("inspector.pdf.viewer"))
        .size(
            Size::Fixed(card_w),
            Size::Fixed(24.0 + 20.0 + 18.0 + 24.0 + hint_h + 24.0 + 18.0),
        )
        .fill(sidebar_surface())
        .border(divider(), 1.0)
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_XL_PLUS, SPACE_XL))
        .gap(SPACE_SM)
        .child(
            El::text(
                fit_text(&title, FS_LABEL, card_w - 28.0, false),
                FS_LABEL,
                fg_text(),
            )
            .medium()
            .size(Size::Grow(1.0), Size::Fixed(20.0)),
        )
        .child(
            El::text(
                fit_text(&details, FS_SMALL, card_w - 28.0, false),
                FS_SMALL,
                accent(),
            )
            .key("viewer.pdf.dims")
            .size(Size::Grow(1.0), Size::Fixed(18.0)),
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
