//! Body of the inspector's file viewer: line rows with gutter and diagnostics, wrapped or plain, and the edit-mode body.

use crate::view::theme::ICON_MD;
use crate::view::theme::{
    ALPHA_DIM, ALPHA_FADED, ALPHA_GHOST, ALPHA_PRESSED, ALPHA_SECONDARY, RADIUS_CHIP, RADIUS_XXS,
};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::Arc;

use lumen_framework::Image;

use super::debug::{DEBUG_PANEL_H, debug_panel};
use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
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
use lumen_core::textfield::code::{max_chars_for, wrap_code_line, wrap_code_line_count_with};
/// Height of the unsaved/conflict banner above the editor.
const PROMPT_H: f32 = 68.0;
/// Most scrollbar markers drawn for one file (search hits and diagnostics).
const MAX_SCROLL_MARKS: usize = 200;

/// Buffer address, length, content fingerprint, frame, rotation and the decoded image.
type ImageCacheEntry = (usize, usize, u64, usize, u8, Arc<Image>);

/// Rasterized SVG viewer image keyed by path and a size + modification-time stamp, with the
/// document's own width and height.
type SvgCacheEntry = (String, u64, u32, u32, Arc<Image>);

thread_local! {
    /// The last rasterized SVG shown in the viewer, so a repaint skips XML parsing and raster work.
    static VIEWER_SVG: RefCell<Option<SvgCacheEntry>> = const { RefCell::new(None) };
    /// The last decoded viewer image, keyed by buffer address/length, a content fingerprint,
    /// frame index and rotation, so a repaint does not decode the same frame again.
    static VIEWER_IMAGE: RefCell<Option<ImageCacheEntry>> = const { RefCell::new(None) };
    /// The transparency checkerboard tile sized to the displayed picture.
    static VIEWER_CHECKER: RefCell<Option<(u32, u32, Arc<Image>)>> = const { RefCell::new(None) };
}

fn image_fingerprint(png: &[u8]) -> u64 {
    let mut hash: u64 = 1469598103934665603;
    let mut push = |byte: u8| {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1099511628211);
    };
    let head = png.len().min(64);
    for byte in &png[..head] {
        push(*byte);
    }
    let tail = png.len().saturating_sub(64).max(head);
    for byte in &png[tail..] {
        push(*byte);
    }
    hash ^ (png.len() as u64)
}

/// Decode the current frame of the viewer image (PNG, JPEG, GIF or WebP, rotated by the
/// view's rotation) into a GPU-ready image; `None` for bad data.
fn decode_image_bytes(state: &State) -> Option<Arc<Image>> {
    let (width, height, rgba) = state.viewer_image_display_rgba()?;
    Image::new(width, height, rgba)
}

/// Premultiplied RGBA from the SVG rasterizer to straight-alpha RGBA for the GPU image.
pub(super) fn unpremultiply(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + u32::from(alpha) / 2) / u32::from(alpha))
                    .min(255) as u8;
            }
        }
    }
    rgba
}

/// Largest SVG document the viewer rasterizes.
const SVG_VIEWER_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Native SVG viewer body: rasterize the document with the icon pipeline's renderer and show it
/// with the same zoom controls as images. `None` when the file cannot be read or parsed.
fn svg_viewer_body(state: &State, path: &str, width: f32, body_h: f32) -> Option<El> {
    let full = state.cwd().join(path);
    // The view runs on every rebuild: key the raster by the file's size and modification time so
    // an unchanged document is never read or hashed again, and refuse a document that large.
    let meta = std::fs::metadata(&full).ok()?;
    if meta.len() > SVG_VIEWER_MAX_BYTES {
        return None;
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_nanos());
    let hash = image_fingerprint(format!("{}:{modified}", meta.len()).as_bytes());
    let cached = VIEWER_SVG.with(|cell| {
        cell.borrow()
            .as_ref()
            .filter(|(known, known_hash, ..)| known == path && *known_hash == hash)
            .map(|entry| (Arc::clone(&entry.4), entry.2, entry.3))
    });
    // The cache holds the document's own size (for the caption) next to its raster.
    let (image, base_w, base_h) = match cached {
        Some(hit) => hit,
        None => {
            let text = String::from_utf8(std::fs::read(&full).ok()?).ok()?;
            let (base_w, base_h) =
                lumen_render::svg_icon::document_dimensions(&text).unwrap_or((512, 512));
            let max_side = 1024u32;
            let scale_down = (max_side as f32 / base_w as f32)
                .min(max_side as f32 / base_h as f32)
                .min(1.0);
            let render_w = ((base_w as f32 * scale_down).round() as u32).clamp(1, max_side);
            let render_h = ((base_h as f32 * scale_down).round() as u32).clamp(1, max_side);
            let rgba = lumen_render::svg_icon::rasterize_colored(
                &text,
                render_w,
                render_h,
                crate::view::brand::BLACK,
            )?;
            let image = Image::new(render_w, render_h, unpremultiply(rgba))?;
            VIEWER_SVG.with(|cell| {
                *cell.borrow_mut() =
                    Some((path.to_owned(), hash, base_w, base_h, Arc::clone(&image)));
            });
            (image, base_w, base_h)
        }
    };
    let view = state.image_view();
    let bar_h = 34.0;
    let image_h = (body_h - bar_h).max(40.0);
    let avail_w = width.max(40.0);
    let avail_h = (image_h - 16.0).max(24.0);
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    let fit = (avail_w / iw.max(1.0))
        .min(avail_h / ih.max(1.0))
        .clamp(0.01, 1.0);
    let scale = match view.zoom {
        crate::state::ImageZoom::Fit => fit,
        crate::state::ImageZoom::Actual => 1.0,
        crate::state::ImageZoom::Custom(value) => value.clamp(0.05, 16.0),
    };
    let (w, h) = ((iw * scale).max(1.0), (ih * scale).max(1.0));
    let x = ((avail_w - w) * 0.5).max(0.0);
    let y = ((avail_h - h) * 0.5).max(0.0);
    let mut canvas = row()
        .key("viewer.svg.canvas")
        .role("img")
        .label(tr("inspector.viewer.image_preview"))
        .size(Size::Grow(1.0), Size::Fixed(image_h))
        .clip();
    if view.checker
        && let Some(pattern) = checker_image(w, h)
    {
        canvas = canvas.child(
            El::image(pattern)
                .key("viewer.svg.checker")
                .absolute(x, y)
                .size(Size::Fixed(w), Size::Fixed(h))
                .radius(RADIUS_XS),
        );
    }
    canvas = canvas.child(
        El::image(image)
            .key("viewer.svg.bitmap")
            .enter(crate::view::widgets::enter::media_stage(&format!(
                "viewer.svg.bitmap.{path}"
            )))
            .absolute(x, y)
            .size(Size::Fixed(w), Size::Fixed(h)),
    );
    let percent = (scale * 100.0).round() as usize;
    let zoom = view.zoom;
    let tools = row()
        .key("viewer.svg.tools")
        .size(Size::Grow(1.0), Size::Fixed(bar_h - 1.0))
        .padding(Edges::xy(10.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .child(
            El::text(
                tr_args(
                    "inspector.viewer.svg_dimensions",
                    &[
                        ("width", Arg::Usize(base_w as usize)),
                        ("height", Arg::Usize(base_h as usize)),
                    ],
                ),
                FS_TINY,
                muted(),
            )
            .key("viewer.svg.dims")
            .fit_content(),
        )
        .child(spacer())
        .child(
            image_tool(
                tr("inspector.viewer.image_fit"),
                "viewer.svg.fit",
                matches!(zoom, crate::state::ImageZoom::Fit),
            )
            .on_press(|s: &mut State| {
                s.image_zoom_fit();
            }),
        )
        .child(
            image_tool(
                tr("inspector.viewer.image_actual"),
                "viewer.svg.actual",
                matches!(zoom, crate::state::ImageZoom::Actual),
            )
            .on_press(|s: &mut State| {
                s.image_zoom_actual();
            }),
        )
        .child(
            image_tool_icon(
                icons::svg(AppIcon::Minus),
                &tr("inspector.pdf.zoom_out"),
                "viewer.svg.zoom_out",
            )
            .label(tr("inspector.viewer.image_zoom_out"))
            .on_press(|s: &mut State| {
                s.image_zoom_out();
            }),
        )
        .child(
            El::text(format!("{percent}%"), FS_TINY, fg_text()) // i18n-ignore
                .key("viewer.svg.percent")
                .size(Size::Fixed(36.0), Size::Fixed(16.0)),
        )
        .child(
            image_tool_icon(
                icons::svg(AppIcon::Plus),
                &tr("inspector.pdf.zoom_in"),
                "viewer.svg.zoom_in",
            )
            .label(tr("inspector.viewer.image_zoom_in"))
            .on_press(|s: &mut State| {
                s.image_zoom_in();
            }),
        )
        .child(
            image_tool(
                tr("inspector.viewer.image_checker"),
                "viewer.svg.checker_toggle",
                view.checker,
            )
            .on_press(|s: &mut State| {
                s.image_toggle_checker();
            }),
        );
    Some(
        col()
            .key("viewer.svg")
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .child(canvas)
            .child(tools),
    )
}

fn decoded_viewer_image(
    state: &State,
    png: &[u8],
    frame: usize,
    rotation: u8,
) -> Option<Arc<Image>> {
    let key = (
        png.as_ptr() as usize,
        png.len(),
        image_fingerprint(png),
        frame,
        rotation,
    );
    if let Some((ptr, len, fingerprint, cached_frame, cached_rot, image)) =
        VIEWER_IMAGE.with(|cache| cache.borrow().clone())
        && (ptr, len, fingerprint, cached_frame, cached_rot) == key
    {
        return Some(image);
    }
    let image = decode_image_bytes(state)?;
    VIEWER_IMAGE.with(|cache| {
        *cache.borrow_mut() = Some((key.0, key.1, key.2, key.3, key.4, Arc::clone(&image)));
    });
    Some(image)
}

/// Checkerboard of two neutral greys behind transparent pixels, one image pixel per logical pixel.
pub(super) fn checker_image(width: f32, height: f32) -> Option<Arc<Image>> {
    let w = width.ceil().clamp(1.0, 4096.0) as u32;
    let h = height.ceil().clamp(1.0, 4096.0) as u32;
    if let Some((cw, ch, image)) = VIEWER_CHECKER.with(|cache| cache.borrow().clone())
        && (cw, ch) == (w, h)
    {
        return Some(image);
    }
    const CELL: u32 = 8;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let dark = ((x / CELL) + (y / CELL)).is_multiple_of(2);
            let value = if dark { 0x8A } else { 0xB4 };
            rgba.extend_from_slice(&[value, value, value, 255]);
        }
    }
    let image = Image::new(w, h, rgba)?;
    VIEWER_CHECKER.with(|cache| {
        *cache.borrow_mut() = Some((w, h, Arc::clone(&image)));
    });
    Some(image)
}

/// Height of the image viewer's bottom information bar.
pub(super) const IMAGE_BAR_H: f32 = 28.0;
/// Height of one image control row (zoom/rotate tools and animation transport).
pub(super) const IMAGE_TOOL_H: f32 = 28.0;

/// One compact text button in the image control rows.
pub(super) fn image_tool(label: impl Into<String>, key: &str, active: bool) -> El {
    let label: String = label.into();
    // The label is painted medium: measure the widest weight so it always fits.
    let width = (text_width_px(&label, FS_SMALL, true) + 16.0).max(26.0);
    let shown = fit_text(&label, FS_SMALL, width - 8.0, true);
    let label_w = text_width_px(&shown, FS_SMALL, true) + 1.0;
    crate::view::widgets::press::Pressable::new(key, label.as_str())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(24.0))
        .fill(if active {
            fg_u8(ALPHA_PRESSED)
        } else {
            Color::TRANSPARENT
        })
        .border(
            if active {
                fg_u8(ALPHA_DIM)
            } else {
                Color::TRANSPARENT
            },
            1.0,
        )
        .radius(RADIUS_XS)
        .center()
        .child(
            El::text(shown, FS_SMALL, if active { fg_text() } else { muted() })
                .medium()
                .size(Size::Fixed(label_w), Size::Fixed(16.0)),
        )
}

/// An icon-only button of the image and document control rows, same height as [`image_tool`].
pub(super) fn image_tool_icon(icon: &'static str, label: &str, key: &str) -> El {
    crate::view::widgets::press::Pressable::new(key, label)
        .frame(row())
        .size(Size::Fixed(26.0), Size::Fixed(24.0))
        .radius(RADIUS_XS)
        .center()
        .child(El::icon(icon, ICON_MD, muted()))
}

/// One row of image tool buttons.
pub(super) fn image_tool_row(state: &State, key: &str, buttons: Vec<El>) -> El {
    let mut row = row()
        .key(key)
        .size(Size::Grow(1.0), Size::Fixed(IMAGE_TOOL_H))
        .padding(Edges::xy(8.0, 0.0))
        .gap(4.0)
        .align(Align::Center);
    for button in buttons {
        row = row.child(button.hover_wash(state));
    }
    row
}

/// A decoded image opened in the viewer: the picture scaled by the zoom mode (fit, 100% or a
/// custom factor) and centred, panned by dragging, optionally rotated and over a checkerboard,
/// with control rows for zoom, rotation, copy and animation transport, and a bottom bar naming
/// the file, its format, dimensions, scale and size.
fn viewer_image_body(state: &State, path: &str, png: &[u8], width: f32, body_h: f32) -> Option<El> {
    let view = state.image_view();
    let frame_count = state.viewer_image_frame_count().max(1);
    let frame = view.frame.min(frame_count.saturating_sub(1));
    let image = decoded_viewer_image(state, png, frame, view.rotation)?;
    let animated = frame_count > 1;
    let narrow_tools = width < 300.0;
    let tool_h = if narrow_tools {
        2.0 * IMAGE_TOOL_H + 1.0
    } else {
        IMAGE_TOOL_H + 1.0
    };
    let anim_h = if animated { IMAGE_TOOL_H + 1.0 } else { 0.0 };
    let bar_h = IMAGE_BAR_H + 1.0;
    let image_h = (body_h - bar_h - tool_h - anim_h).max(40.0);
    let avail_w = width.max(40.0);
    let avail_h = (image_h - 16.0).max(24.0);
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    let fit = (avail_w / iw.max(1.0))
        .min(avail_h / ih.max(1.0))
        .clamp(0.01, 1.0);
    state.image_note_fit(fit);
    let scale = match view.zoom {
        crate::state::ImageZoom::Fit => fit,
        crate::state::ImageZoom::Actual => 1.0,
        crate::state::ImageZoom::Custom(value) => value.clamp(0.05, 16.0),
    };
    let (w, h) = ((iw * scale).max(1.0), (ih * scale).max(1.0));
    let max_pan_x = ((w - avail_w) * 0.5).max(0.0);
    let max_pan_y = ((h - avail_h) * 0.5).max(0.0);
    let pan_x = view.pan.0.clamp(-max_pan_x, max_pan_x);
    let pan_y = view.pan.1.clamp(-max_pan_y, max_pan_y);
    let x = (avail_w - w) * 0.5 + pan_x;
    let y = (avail_h - h) * 0.5 + pan_y;

    let mut canvas = row()
        .key("viewer.image.canvas")
        .role("img")
        .label(tr("inspector.viewer.image_preview"))
        .size(Size::Grow(1.0), Size::Fixed(image_h))
        .clip();
    if view.checker
        && let Some(pattern) = checker_image(w, h)
    {
        canvas = canvas.child(
            El::image(pattern)
                .key("viewer.image.checker")
                .absolute(x, y)
                .size(Size::Fixed(w), Size::Fixed(h))
                .radius(RADIUS_XS),
        );
    }
    canvas = canvas.child(
        El::image(image)
            .key("viewer.image.bitmap")
            .enter(crate::view::widgets::enter::media_stage(&format!(
                "viewer.image.bitmap.{path}.{frame}"
            )))
            .absolute(x, y)
            .size(Size::Fixed(w), Size::Fixed(h))
            .radius(RADIUS_XS),
    );

    let zoom = view.zoom;
    let zoom_buttons = vec![
        image_tool(
            tr("inspector.viewer.image_fit"),
            "viewer.image.tool.fit",
            matches!(zoom, crate::state::ImageZoom::Fit),
        )
        .on_press(|s: &mut State| {
            s.image_zoom_fit();
        }),
        image_tool(
            tr("inspector.viewer.image_actual"),
            "viewer.image.tool.actual",
            matches!(zoom, crate::state::ImageZoom::Actual),
        )
        .on_press(|s: &mut State| {
            s.image_zoom_actual();
        }),
        image_tool_icon(
            icons::svg(AppIcon::Minus),
            &tr("inspector.pdf.zoom_out"),
            "viewer.image.tool.zoom_out",
        )
        .on_press(|s: &mut State| {
            s.image_zoom_out();
        }),
        image_tool_icon(
            icons::svg(AppIcon::Plus),
            &tr("inspector.pdf.zoom_in"),
            "viewer.image.tool.zoom_in",
        )
        .on_press(|s: &mut State| {
            s.image_zoom_in();
        }),
    ];
    let action_buttons = vec![
        image_tool(
            tr("inspector.viewer.image_rotate"),
            "viewer.image.tool.rotate",
            view.rotation != 0,
        )
        .on_press(|s: &mut State| {
            s.image_rotate();
        }),
        image_tool(
            tr("inspector.viewer.image_checker"),
            "viewer.image.tool.checker",
            view.checker,
        )
        .on_press(|s: &mut State| {
            s.image_toggle_checker();
        }),
        image_tool(
            tr("inspector.viewer.image_copy"),
            "viewer.image.tool.copy",
            false,
        )
        .on_press(|s: &mut State| {
            s.copy_viewer_image();
        }),
    ];
    let tool_rows = if narrow_tools {
        vec![
            image_tool_row(state, "viewer.image.tools", zoom_buttons),
            image_tool_row(state, "viewer.image.tools.actions", action_buttons),
        ]
    } else {
        let mut all = zoom_buttons;
        all.extend(action_buttons);
        vec![image_tool_row(state, "viewer.image.tools", all)]
    };
    let transport = if animated {
        let play_label = if view.playing {
            tr("inspector.viewer.image_pause")
        } else {
            tr("inspector.viewer.image_play")
        };
        let counter = format!("{} / {frame_count}", frame + 1); // i18n-ignore
        let counter_w = text_width_px(&counter, FS_TINY, true) + 16.0;
        Some(
            row()
                .key("viewer.image.transport")
                .size(Size::Grow(1.0), Size::Fixed(IMAGE_TOOL_H))
                .padding(Edges::xy(8.0, 0.0))
                .gap(4.0)
                .align(Align::Center)
                .child(
                    image_tool(&play_label, "viewer.image.tool.play", view.playing).on_press(
                        |s: &mut State| {
                            s.image_frame_toggle_play();
                        },
                    ),
                )
                .child(
                    image_tool(
                        tr("inspector.viewer.image_prev"),
                        "viewer.image.tool.prev",
                        false,
                    )
                    .on_press(|s: &mut State| {
                        s.image_frame_step(-1);
                    }),
                )
                .child(
                    image_tool(
                        tr("inspector.viewer.image_next"),
                        "viewer.image.tool.next",
                        false,
                    )
                    .on_press(|s: &mut State| {
                        s.image_frame_step(1);
                    }),
                )
                .child(
                    El::mono(counter, FS_TINY, muted())
                        .key("viewer.image.frame")
                        .size(Size::Fixed(counter_w), Size::Fixed(16.0)),
                ),
        )
    } else {
        None
    };

    let (path, size) = state.inspector().viewer.as_ref().map_or_else(
        || (String::new(), 0),
        |viewer| (viewer.path.clone(), viewer.size),
    );
    let name = path.rsplit('/').next().unwrap_or(path.as_str());
    let extension = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_uppercase())
        .filter(|ext| ext.len() <= 5 && !ext.contains('/'))
        .unwrap_or_default();
    let percent = (scale * 100.0).round() as u32;
    let mut meta = format!("{} × {}", iw as u32, ih as u32);
    if !extension.is_empty() {
        let _ = write!(meta, " · {extension}");
    }
    let percent_arg = Arg::Usize(percent as usize);
    let size_text = format_bytes(size);
    let size_arg = Arg::Str(&size_text);
    if matches!(zoom, crate::state::ImageZoom::Fit) {
        meta.push_str(&tr_args(
            "inspector.viewer.image_fit_meta",
            &[("percent", percent_arg), ("size", size_arg)],
        ));
    } else {
        meta.push_str(&tr_args(
            "inspector.viewer.image_zoom_meta",
            &[("percent", percent_arg), ("size", size_arg)],
        ));
    }
    let name_w = ((width - 200.0) * 0.5).clamp(48.0, 180.0);
    let name_shown = fit_text(name, FS_TINY, name_w, false);
    let meta_w = (width - name_w - 48.0).max(60.0);
    let meta_shown = fit_text(&meta, FS_TINY, meta_w, false);
    let mut body = col()
        .key("viewer.image")
        .role("image")
        .label(tr("inspector.viewer.image_preview"))
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(0.0)
        .child(canvas)
        .child(hairline(divider(), 1.0));
    for tool_row in tool_rows {
        body = body.child(tool_row).child(hairline(divider(), 1.0));
    }
    if let Some(transport) = transport {
        body = body.child(transport).child(hairline(divider(), 1.0));
    }
    Some(
        body.child(hairline(divider(), 1.0)).child(
            row()
                .key("viewer.image.bar")
                .size(Size::Grow(1.0), Size::Fixed(IMAGE_BAR_H))
                .padding(Edges::xy(12.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .child(
                    El::text(name_shown, FS_TINY, fg_text())
                        .key("viewer.image.name")
                        .medium()
                        .size(Size::Fixed(name_w), Size::Fixed(16.0)),
                )
                .child(spacer())
                .child(
                    El::text(meta_shown, FS_TINY, muted())
                        .key("viewer.image.details")
                        .size(Size::Fixed(meta_w), Size::Fixed(16.0)),
                ),
        ),
    )
}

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

/// Wrap the viewer body with the editor reveal flash overlay while a link that opened an
/// already-visible document plays its 1.2 s tint.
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

/// The unsaved/conflict banner (when open) above the editor/viewer body.
pub(in crate::view) fn viewer_prompt_and_body(state: &State, width: f32, body_h: f32) -> El {
    if let Some(prompt) = state.edit_prompt()
        && state.inspector().viewer.is_some()
    {
        if matches!(prompt, EditPrompt::Conflict) {
            let (banner_h, banner) = conflict_prompt_banner(state, width);
            let crumbs = viewer_breadcrumb_row(state, width);
            let crumb_h = if crumbs.is_some() { BREADCRUMB_H } else { 0.0 };
            let mut outer = col()
                .size(Size::Grow(1.0), Size::Fixed(body_h))
                .child(banner);
            if let Some(crumbs) = crumbs {
                outer = outer.child(crumbs);
            }
            return outer.child(viewer_body_inner(
                state,
                width,
                (body_h - banner_h - crumb_h).max(40.0),
            ));
        }
        let crumbs = viewer_breadcrumb_row(state, width);
        let crumb_h = if crumbs.is_some() { BREADCRUMB_H } else { 0.0 };
        let mut outer = col()
            .size(Size::Grow(1.0), Size::Fixed(body_h))
            .child(edit_prompt_banner(state, prompt, width))
            .child(hairline(divider(), 1.0));
        if let Some(crumbs) = crumbs {
            outer = outer.child(crumbs);
        }
        return outer.child(viewer_body_inner(
            state,
            width,
            (body_h - PROMPT_H - 1.0 - crumb_h).max(40.0),
        ));
    }
    viewer_body_inner(state, width, body_h)
}

/// The external-change conflict banner: one row with the warning on the left (wrapping when
/// narrow) and the outline/ghost actions on the right, on an amber-tinted strip. Returns its
/// total height (row plus its bottom border) and the element.
fn conflict_prompt_banner(state: &State, width: f32) -> (f32, El) {
    let message = tr("inspector.viewer.conflict_message");
    let actions: Vec<(String, &str, PromptChoice)> = vec![
        (
            tr("inspector.viewer.compare"),
            "prompt.compare",
            PromptChoice::Compare,
        ),
        (
            tr("inspector.viewer.reload_from_disk"),
            "prompt.reload",
            PromptChoice::Reload,
        ),
        (
            tr("inspector.viewer.overwrite"),
            "prompt.overwrite",
            PromptChoice::Overwrite,
        ),
        (
            tr("inspector.viewer.keep_my_edits"),
            "prompt.cancel",
            PromptChoice::Cancel,
        ),
    ];
    // Reference `Button size="xs"`: 12px medium label, 8px side padding, 1px border, 24px tall.
    let widths: Vec<f32> = actions
        .iter()
        .map(|(label, _, _)| (text_width_px(label, FS_SMALL, true) + 18.0).ceil())
        .collect();
    let actions_w: f32 = widths.iter().sum::<f32>() + 4.0 * 3.0;
    let inner_w = (width - 32.0).max(80.0);
    let text_budget = (inner_w - 14.0 - 8.0 - 12.0 - actions_w).max(60.0);
    let lines = wrap_to_width(&message, FS_SMALL, text_budget, true);
    let line_count = lines.len().max(1) as f32;
    let text_h = (line_count * 16.0).max(24.0);
    let row_h = (text_h + 16.0).max(40.0);
    let total_h = row_h + 1.0;
    let amber = crate::view::brand::SEARCH_AMBER;
    let bg = over(amber.alpha(26), t().editor_surface);
    let border = over(amber.alpha(51), bg);
    let icon_color = crate::view::brand::FIND_ICON_AMBER.get();
    let (outline_fill, outline_border) = if t().dark {
        (
            crate::view::brand::FIND_OUTLINE_FILL_DARK,
            crate::view::brand::FIND_OUTLINE_BORDER_DARK,
        )
    } else {
        (t().background, t().input)
    };
    let mut text_col = col()
        .size(Size::Fixed(text_budget), Size::Fixed(text_h))
        .gap(0.0)
        .justify(Justify::Center);
    for line in lines {
        text_col = text_col.child(
            El::text(line, FS_SMALL, fg_text())
                .medium()
                .size(Size::Fixed(text_budget), Size::Fixed(16.0)),
        );
    }
    let mut actions_row = row()
        .size(Size::Fixed(actions_w), Size::Fixed(24.0))
        .gap(4.0)
        .align(Align::Center);
    for ((label, key, choice), w) in actions.into_iter().zip(widths) {
        let hovered = is_hovered(state, key);
        let ghost = choice == PromptChoice::Cancel;
        let mut btn = crate::view::widgets::press::Pressable::new(key, &label)
            .frame(row())
            .size(Size::Fixed(w), Size::Fixed(24.0))
            .radius(RADIUS_SM)
            .center();
        if ghost {
            btn = btn.fill(if hovered {
                fg_u8(ALPHA_HOVER)
            } else {
                Color::TRANSPARENT
            });
        } else {
            btn = btn
                .fill(if hovered {
                    over(t().foreground.alpha(12), outline_fill)
                } else {
                    outline_fill
                })
                .border(outline_border, 1.0);
        }
        actions_row = actions_row.child(
            btn.on_press(move |s: &mut State| s.resolve_edit_prompt(choice))
                .child(
                    El::text(label, FS_SMALL, fg_text())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                ),
        );
    }
    let left = row()
        .size(
            Size::Fixed((14.0 + 8.0 + text_budget).min(inner_w)),
            Size::Fixed(row_h - 16.0),
        )
        .gap(8.0)
        .align(Align::Center)
        .child(
            El::icon(icons::svg(AppIcon::TriangleAlert), ICON_MD, icon_color)
                .size(Size::Fixed(14.0), Size::Fixed(14.0)),
        )
        .child(text_col);
    let banner = col()
        .key("editor.prompt")
        .role("group")
        .label(tr("inspector.viewer.unsaved_changes"))
        .size(Size::Grow(1.0), Size::Fixed(total_h))
        .gap(0.0)
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(row_h))
                .fill(bg)
                .padding(Edges::xy(16.0, 8.0))
                .gap(12.0)
                .align(Align::Center)
                .child(left)
                .child(actions_row),
        )
        .child(hairline(border, 1.0));
    (total_h, banner)
}

/// The pending action named in the unsaved-changes banner, in the interface language.
fn pending_action_label(action: &PendingAction) -> String {
    if crate::view::i18n::lang() == crate::state::i18n::Language::En {
        return action.label();
    }
    match action {
        PendingAction::Open(path) => tr_args(
            "inspector.viewer.action.open_path",
            &[("path", Arg::Str(path))],
        ),
        PendingAction::CloseViewer => tr("inspector.viewer.action.back"),
        PendingAction::LeaveEdit => tr("inspector.viewer.action.leave"),
        PendingAction::CloseTab(_) => tr("inspector.viewer.action.close"),
    }
}

/// Banner with explicit choices when unsaved edits block an action or the file changed on disk.
fn edit_prompt_banner(state: &State, prompt: &EditPrompt, width: f32) -> El {
    let file = state
        .inspector()
        .editor
        .map(|editor| {
            let name = editor.path.rsplit('/').next().unwrap_or(&editor.path);
            shorten(name, 28)
        })
        .unwrap_or_default();
    let (message, buttons): (String, Vec<(String, &str, PromptChoice)>) = match prompt {
        EditPrompt::Unsaved(action) => (
            tr_args(
                "inspector.viewer.unsaved_changes_in",
                &[
                    ("file", Arg::Str(&file)),
                    ("action", Arg::Str(&pending_action_label(action))),
                ],
            ),
            vec![
                (
                    tr("inspector.viewer.save"),
                    "prompt.save",
                    PromptChoice::Save,
                ),
                (
                    tr("inspector.viewer.discard"),
                    "prompt.discard",
                    PromptChoice::Discard,
                ),
                (
                    tr("inspector.viewer.cancel"),
                    "prompt.cancel",
                    PromptChoice::Cancel,
                ),
            ],
        ),
        EditPrompt::Conflict => (
            tr("inspector.viewer.conflict_message"),
            vec![
                (
                    tr("inspector.viewer.compare"),
                    "prompt.compare",
                    PromptChoice::Compare,
                ),
                (
                    tr("inspector.viewer.reload_from_disk"),
                    "prompt.reload",
                    PromptChoice::Reload,
                ),
                (
                    tr("inspector.viewer.overwrite"),
                    "prompt.overwrite",
                    PromptChoice::Overwrite,
                ),
                (
                    tr("inspector.viewer.keep_my_edits"),
                    "prompt.cancel",
                    PromptChoice::Cancel,
                ),
            ],
        ),
    };
    let mut buttons_row = row()
        .size(Size::Grow(1.0), Size::Fixed(26.0))
        .gap(6.0)
        .align(Align::Center);
    for (label, key, choice) in buttons {
        let w = (text_width_px(&label, FS_SMALL, false) + 24.0).max(54.0);
        buttons_row = buttons_row.child(
            small_button(state, &label, key, w)
                .border(fg_u8(ALPHA_GHOST), 1.0)
                .on_press(move |s: &mut State| s.resolve_edit_prompt(choice)),
        );
    }
    col()
        .key("editor.prompt")
        .role("group")
        .label(tr("inspector.viewer.unsaved_changes"))
        .size(Size::Grow(1.0), Size::Fixed(PROMPT_H))
        .fill(crate::theme_tokens::mix_alpha(
            if matches!(prompt, EditPrompt::Conflict) {
                t().warning_text
            } else {
                t().callout_note
            },
            12.0,
            255,
        ))
        .padding(Edges::xy(10.0, 8.0))
        .gap(6.0)
        .child(
            El::text(
                fit_text(&message, FS_SMALL, (width - 20.0).max(80.0), false),
                FS_SMALL,
                fg_text(),
            )
            .size(Size::Grow(1.0), Size::Fixed(16.0)),
        )
        .child(buttons_row)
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
    if state.viewer_pdf_active() && !state.inspector().edit_mode {
        return super::viewer_pdf::viewer_pdf_body(state, width, body_h);
    }
    if state.viewer_media_active() && !state.inspector().edit_mode {
        return super::viewer_media::viewer_media_body(state, width, body_h);
    }
    if lower_path.ends_with(".svg")
        && !viewer.is_binary
        && !state.inspector().edit_mode
        && let Some(body) = svg_viewer_body(state, &viewer.path, width, body_h)
    {
        return body;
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
fn viewer_split_preview_body(state: &State, lines: &[String], width: f32, body_h: f32) -> El {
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

/// The gutter dot of a breakpoint: filled for a plain one, a smaller inner dot when it has a
/// condition or hit count, a ring for a log point, a faint ring while the adapter has not placed it.
fn breakpoint_marker(mark: crate::state::BpMark) -> El {
    use crate::state::BpMark;
    let dot = row()
        .size(Size::Fixed(8.0), Size::Fixed(8.0))
        .radius(RADIUS_XS)
        .absolute(32.0, 5.0);
    match mark {
        BpMark::Plain => dot.fill(t().destructive),
        BpMark::Conditional => dot.fill(t().destructive).border(t().warning_text, 1.5),
        BpMark::Log => dot.border(t().destructive, 1.5),
        BpMark::Unverified => dot.border(muted(), 1.0),
    }
}

/// Height of the Debug panel while it is open.
fn debug_height(state: &State) -> f32 {
    if state.debug_panel_open() {
        DEBUG_PANEL_H
    } else {
        0.0
    }
}

/// What decides a source line's tint.
#[derive(Clone, Copy)]
struct LineFlags {
    has_match: bool,
    current_match: bool,
    selected_line: bool,
    diff_line: bool,
}

/// The row shell of one source line: search-match, selected-line and diff tints.
fn viewer_line_row(flags: LineFlags, line: &str, row_h: f32) -> El {
    let LineFlags {
        has_match,
        current_match,
        selected_line,
        diff_line,
    } = flags;
    let line_row = row()
        .size(Size::Grow(1.0), Size::Fixed(row_h))
        .radius(RADIUS_XS)
        .padding(Edges::xy(10.0, 0.0))
        .gap(0.0)
        .align(Align::Start);
    if current_match {
        line_row
            .fill(fg_u8(ALPHA_PRESSED))
            .border(fg_u8(ALPHA_FADED), 1.0)
    } else if has_match || selected_line {
        line_row.fill(fg_u8(ALPHA_SOFT))
    } else if diff_line && line.starts_with('+') && !line.starts_with("+++") {
        line_row.fill(t().diff_added_background)
    } else if diff_line && line.starts_with('-') && !line.starts_with("---") {
        line_row.fill(t().diff_removed_background)
    } else if diff_line && line.starts_with("@@") {
        line_row.fill(crate::theme_tokens::mix_alpha(t().callout_note, 12.0, 255))
    } else {
        line_row
    }
}

/// Source view: numbered, wrapped, syntax-tinted rows for the visible window only.
pub(super) fn viewer_code_body(state: &State, width: f32, body_h: f32) -> El {
    let Some(viewer) = state.inspector().viewer else {
        return col().size(Size::Grow(1.0), Size::Fixed(body_h));
    };
    let lang = file_lang(&viewer.path);
    // The minimap takes the right edge; everything else lays out in what is left.
    let minimap_w = if state.minimap_visible(width) {
        super::viewer_minimap::MINIMAP_W
    } else {
        0.0
    };
    let width = width - minimap_w;
    let prefs = state.settings_ui().prefs();
    let font_size = prefs.editor_font_size();
    let row_h = prefs.editor_row_height(font_size);
    let code_type = |mut el: El| {
        let mut el2 = el.ligatures(prefs.editor_ligatures_enabled()).weight(
            lumen_framework::FontWeight::from_value(prefs.editor_font_weight()),
        );
        if let Some(family) = prefs.editor_font_family() {
            el2 = el2.font_family(family);
        }
        el = el2;
        el
    };
    let wrap = prefs.word_wrap();
    let max_chars = if wrap {
        let measured = (((width - 24.0 - 40.0) / (font_size * 0.605)).max(16.0)) as usize;
        // Keep the default 13px width on the shared helper's exact integer boundary.
        if (font_size - 13.0).abs() < 0.01 {
            max_chars_for(width)
        } else {
            measured
        }
    } else {
        1_000_000
    };
    let editing = state.inspector().edit_mode && state.inspector().editor.is_some();
    let folds: std::collections::HashMap<usize, usize> = state.editor_folds().into_iter().collect();
    let fold_end = |line: usize| folds.get(&line).copied();
    // Lines that open an indentation block: a chevron in the gutter folds or unfolds them.
    let foldable: Vec<usize> = state
        .editor_fold_ranges()
        .into_iter()
        .map(|(first, _)| first)
        .collect();
    let marks = state.editor_marks();
    let (show_numbers, relative_numbers) = if editing {
        state.editor_number_mode()
    } else {
        (true, false)
    };
    // A buffer ending in a line break has one more (empty) row for the caret to sit on.
    let extra_row = editing
        && state
            .inspector()
            .editor
            .is_some_and(|editor| editor.text.is_empty() || editor.text.ends_with('\n'));
    let view_h = (body_h - 16.0).max(40.0);
    let show_footer = viewer.truncated;
    // Row counts come from the cached index: building a frame never walks the whole file.
    let total_rows = state.viewer_total_rows(max_chars, extra_row);
    let footer_h = if show_footer { 28.0 } else { 0.0 };
    let total_h = total_rows as f32 * row_h + footer_h;
    state.report_viewer_extent(&viewer.path, total_h, view_h);
    let max_scroll = (total_h - view_h).max(0.0);
    let scroll_top = state.scroll().viewer_scroll.clamp(0.0, max_scroll);
    let sticky_symbol = state.viewer_sticky_symbol();
    let window_h = (view_h - if sticky_symbol.is_some() { row_h } else { 0.0 }).max(row_h);
    let mut children: Vec<El> = Vec::new();
    let breakpoint_marks: Vec<(usize, crate::state::BpMark)> = if editing {
        state.editor_breakpoint_marks()
    } else {
        Vec::new()
    };
    let stopped_line = if editing {
        state.editor_debug_line()
    } else {
        None
    };
    let mut caret_anchor: Option<(f32, f32)> = None;
    if viewer.lines.is_empty() && !extra_row {
        children.push(
            El::text(tr("inspector.viewer.empty_file"), FS_LABEL, muted())
                .size(Size::Grow(1.0), Size::Fixed(26.0))
                .padding(Edges::xy(14.0, 0.0)),
        );
    } else {
        let first_visible = (scroll_top / row_h).ceil().max(0.0) as usize;
        let last_visible = (((scroll_top + window_h) / row_h).floor().max(0.0) as usize)
            .min(total_rows.saturating_sub(1));
        if let Some(sticky) = sticky_symbol.as_ref() {
            children.push(
                row()
                    .key("viewer.sticky")
                    .role("status")
                    .label(tr_args(
                        "inspector.viewer.enclosing",
                        &[
                            ("kind", Arg::Str(sticky.kind.label())),
                            ("name", Arg::Str(&sticky.name)),
                        ],
                    ))
                    .size(Size::Grow(1.0), Size::Fixed(row_h))
                    .fill(sidebar_surface())
                    .border(divider(), 1.0)
                    .radius(RADIUS_XS)
                    .padding(Edges::xy(10.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(
                        El::mono(sticky.kind.glyph(), FS_CAPTION, accent())
                            .size(Size::Fixed(16.0), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::mono(shorten(&sticky.name, 36), FS_SMALL, fg_text())
                            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                    )
                    .child(
                        El::mono(
                            tr_args(
                                "inspector.viewer.line_n",
                                &[("n", Arg::Usize(sticky.line + 1))],
                            ),
                            FS_TINY,
                            muted(),
                        )
                        .size(Size::Fixed(52.0), Size::Fixed(LINE_H_SMALL)),
                    ),
            );
        }
        let line_at = |index: usize| viewer.lines.get(index).map_or("", String::as_str);
        let line_total = viewer.lines.len() + usize::from(extra_row);
        // The lines on screen as (line, wrapped rows, first row), found from the row index.
        let mut visible: Vec<(usize, usize, usize)> = Vec::new();
        let (mut line_index, mut row_index) = state.viewer_line_at_row(first_visible);
        let mut scratch = Vec::new();
        while line_index < line_total && row_index <= last_visible {
            if let Some(last) = fold_end(line_index) {
                visible.push((line_index, 1, row_index));
                row_index += 1;
                line_index = last + 1;
                continue;
            }
            let count = if wrap {
                wrap_code_line_count_with(line_at(line_index), max_chars, &mut scratch).max(1)
            } else {
                1
            };
            visible.push((line_index, count, row_index));
            row_index += count;
            line_index += 1;
        }
        // Lines on screen, for the decorations the editor draws on them.
        let decor = match (editing, visible.first(), visible.last()) {
            (true, Some(first), Some(last)) => state.editor_decor(first.0..last.0 + 1),
            (true, _, _) => state.editor_decor(0..1),
            _ => Default::default(),
        };
        let syntax = crate::state::Syntax::of(&viewer.path);
        let guide_unit = crate::state::indent_unit(&viewer.lines);
        // Comments and strings opened above the window: scanned once, forward only.
        let mut carry = crate::state::Carry::default();
        let mut scanned = 0usize;
        for (line_index, _count, row_index) in visible {
            let line = line_at(line_index);
            while scanned < line_index {
                carry = syntax.advance(carry, line_at(scanned));
                scanned += 1;
            }
            let mut chunk_carry = carry;
            if let Some(last) = fold_end(line_index) {
                if row_index < first_visible || row_index > last_visible {
                    continue;
                }
                let placeholder = fold_placeholder(last - line_index + 1, line);
                let number = if show_numbers {
                    format!("{:>4}", line_index + 1)
                } else {
                    String::new()
                };
                let flags = LineFlags {
                    has_match: viewer.search_matches.contains(&line_index),
                    current_match: false,
                    selected_line: viewer.selected_line == Some(line_index),
                    diff_line: viewer.path.starts_with("git diff")
                        || viewer.path.starts_with("diff "),
                };
                let mut line_row = crate::view::widgets::press::Pressable::new(
                    format!("fold.{line_index}"),
                    tr_args(
                        "a11y_i18n.plural.inspector.viewer.unfold_lines",
                        &[("n", Arg::Usize(last - line_index + 1))],
                    ),
                )
                .frame(viewer_line_row(flags, &placeholder, row_h));
                if editing {
                    line_row = line_row.key(format!("edit.{line_index}.0.0"));
                }
                line_row = line_row.on_press(move |s: &mut State| s.toggle_fold(line_index));
                children.push(
                    line_row
                        .child(
                            El::mono(number, FS_CAPTION, dim())
                                .size(Size::Fixed(40.0), Size::Fixed(row_h)),
                        )
                        .child(code_type(El::mono(placeholder, font_size, muted()))),
                );
                continue;
            }
            let mut chunk_start = 0usize;
            let chunks = if wrap {
                wrap_code_line(line, max_chars)
            } else {
                vec![line.to_owned()]
            };
            let chunk_count = chunks.len();
            for (chunk_index, chunk) in chunks.into_iter().enumerate() {
                let chunk_chars = chunk.chars().count();
                let chunk_range = (chunk_start, chunk_start + chunk_chars);
                chunk_start += chunk_chars;
                let global_row = row_index + chunk_index;
                let row_carry = chunk_carry;
                chunk_carry = syntax.advance(chunk_carry, &chunk);
                if global_row < first_visible || global_row > last_visible {
                    continue;
                }
                let number = if chunk_index == 0 && show_numbers {
                    match (relative_numbers, marks.as_ref()) {
                        (true, Some(marks)) if marks.caret.0 != line_index => {
                            format!("{:>4}", marks.caret.0.abs_diff(line_index))
                        }
                        _ => format!("{:>4}", line_index + 1),
                    }
                } else {
                    String::new()
                };
                let flags = LineFlags {
                    has_match: viewer.search_matches.contains(&line_index),
                    current_match: viewer.search_matches.get(viewer.search_index)
                        == Some(&line_index),
                    selected_line: viewer.selected_line == Some(line_index),
                    diff_line: viewer.path.starts_with("git diff")
                        || viewer.path.starts_with("diff "),
                };
                let breakpoint_here = if editing && chunk_index == 0 {
                    breakpoint_marks
                        .iter()
                        .find(|(line, _)| *line == line_index)
                        .map(|(_, mark)| *mark)
                } else {
                    None
                };
                let stopped_here = stopped_line == Some(line_index);
                let mut line_row = viewer_line_row(flags, line, row_h);
                if stopped_here {
                    line_row = line_row.fill(t().warning_text.alpha(46));
                }
                if let Some(mark) = breakpoint_here {
                    line_row = line_row.child(breakpoint_marker(mark));
                }
                if chunk_index == 0
                    && foldable.contains(&line_index)
                    && !folds.iter().any(|(f, _)| *f == line_index)
                {
                    let open = line_index;
                    line_row = line_row.child(
                        crate::view::widgets::press::Pressable::new(
                            format!("fold.{line_index}"),
                            tr_args(
                                "inspector.viewer.fold_line",
                                &[("n", Arg::Usize(line_index + 1))],
                            ),
                        )
                        .build(
                            row()
                                .size(Size::Fixed(12.0), Size::Fixed(14.0))
                                .absolute(0.0, 2.0)
                                .center()
                                .child(El::text("▾", FS_TINY, muted())),
                            move |s: &mut State| s.toggle_fold(open),
                        ),
                    );
                }
                if chunk_index == 0 {
                    for col in crate::state::indent_guides(&viewer.lines, line_index, guide_unit) {
                        // A blank line has no text to measure: space widths stand in.
                        let mut upto: String = line.chars().take(col).collect();
                        let short = col - upto.chars().count();
                        upto.extend(std::iter::repeat_n(' ', short));
                        line_row = line_row.child(
                            row()
                                .size(Size::Fixed(1.0), Size::Fixed(row_h))
                                .fill(divider())
                                .absolute(40.0 + mono_width(&upto, font_size), 0.0),
                        );
                    }
                }
                if editing {
                    // Clicks place the caret: the key carries the row's line and character range.
                    line_row = line_row.key(format!(
                        "edit.{line_index}.{}.{}",
                        chunk_range.0, chunk_range.1
                    ));
                } else if chunk_index == 0 {
                    line_row = crate::view::widgets::press::Pressable::new(
                        format!("viewline.{line_index}"),
                        tr_args(
                            "inspector.viewer.select_line",
                            &[("n", Arg::Usize(line_index + 1))],
                        ),
                    )
                    .frame(line_row)
                    .on_press(move |s: &mut State| s.select_viewer_line(line_index));
                }
                let last_chunk = chunk_index + 1 == chunk_count;
                if let Some(marks) = marks.as_ref() {
                    line_row = editor_row_marks(
                        line_row,
                        RowGeom {
                            chunk: &chunk,
                            chunk_range,
                            last_chunk,
                            line_index,
                            line_chars: line.chars().count(),
                            font_size,
                        },
                        marks,
                        &decor,
                    );
                    if marks.caret.0 == line_index
                        && marks.caret.1 >= chunk_range.0
                        && (marks.caret.1 < chunk_range.1
                            || (last_chunk && marks.caret.1 <= chunk_range.1))
                    {
                        let upto: String =
                            chunk.chars().take(marks.caret.1 - chunk_range.0).collect();
                        let y = 8.0 + global_row as f32 * row_h - scroll_top + row_h;
                        caret_anchor = Some((50.0 + mono_width(&upto, font_size), y));
                    }
                }
                if let Some((_, severity)) = decor
                    .gutter
                    .iter()
                    .find(|(l, _)| *l == line_index)
                    .filter(|_| chunk_index == 0)
                {
                    line_row = line_row.child(
                        row()
                            .size(Size::Fixed(6.0), Size::Fixed(6.0))
                            .radius(RADIUS_CHIP)
                            .fill(severity_color(*severity))
                            .absolute(0.0, 7.0),
                    );
                }
                // Only the first wrapped row carries the line's gutter key: continuation rows
                // stay a plain spacer so one line never produces duplicate accessibility keys.
                let gutter = if chunk_index == 0 {
                    crate::view::widgets::press::Pressable::new(
                        format!("edit.gutter.{line_index}"),
                        tr_args(
                            "inspector.viewer.toggle_breakpoint",
                            &[("n", Arg::Usize(line_index + 1))],
                        ),
                    )
                    .frame(row().key(format!("edit.gutter.{line_index}")))
                    .on_press(move |s: &mut State| s.toggle_breakpoint(line_index))
                    .size(Size::Fixed(40.0), Size::Fixed(row_h))
                    .align(Align::Center)
                    .child(
                        El::mono(number, FS_CAPTION, dim())
                            .size(Size::Fixed(40.0), Size::Fixed(LINE_H_SMALL)),
                    )
                } else {
                    El::mono(String::new(), FS_CAPTION, dim())
                        .size(Size::Fixed(40.0), Size::Fixed(row_h))
                };
                // Inline blame: who last changed this line, after its text.
                if last_chunk && let Some(note) = state.inline_blame(line_index) {
                    let left = 46.0 + mono_width(&chunk, font_size) + 24.0;
                    let room = (width - left - 20.0).max(0.0);
                    if room >= 80.0 {
                        let shown = fit_text(&note, FS_CAPTION, room, false);
                        let shown_w = text_width_px(&shown, FS_CAPTION, false) + 1.0;
                        line_row = line_row.child(
                            El::text(shown, FS_CAPTION, dim())
                                .key(format!("viewer.blame.{line_index}"))
                                .absolute(left, (row_h - LINE_H_SMALL) * 0.5)
                                .size(Size::Fixed(shown_w), Size::Fixed(LINE_H_SMALL)),
                        );
                    }
                }
                children.push(line_row.child(gutter).child(editor_line_code(
                    state,
                    editing,
                    line_index,
                    (&chunk, chunk_range, last_chunk),
                    (lang, row_carry),
                    font_size,
                    row_h,
                )));
            }
        }
    }
    if show_footer && scroll_top + view_h >= total_rows as f32 * row_h - 0.5 {
        let message = if viewer.is_binary {
            tr_args(
                "inspector.viewer.preview_truncated_hex",
                &[("size", Arg::Str(&format_bytes(viewer.size)))],
            )
        } else {
            tr_args(
                "a11y_i18n.plural.inspector.viewer.preview_truncated_lines",
                &[
                    ("lines", Arg::Str(&viewer.lines.len().to_string())),
                    ("size", Arg::Str(&format_bytes(viewer.size))),
                ],
            )
        };
        children.push(
            El::text(
                fit_text(&message, FS_CAPTION, (width - 28.0).max(80.0), false),
                FS_CAPTION,
                muted(),
            )
            .size(Size::Grow(1.0), Size::Fixed(28.0))
            .padding(Edges::xy(14.0, 0.0)),
        );
    }
    let mut overlays: Vec<El> = Vec::new();
    // Scrollbar markers in the same 12px lane: search hits and diagnostics, without a minimap.
    let mark_y = |line: usize| -> f32 {
        if total_rows == 0 {
            return 8.0;
        }
        let row = state
            .viewer_row_for_line(line)
            .min(total_rows.saturating_sub(1));
        8.0 + (view_h - 4.0) * (row as f32 / total_rows as f32)
    };
    let mut marks: Vec<(f32, Color, String)> = Vec::new();
    let current_match = viewer.search_matches.get(viewer.search_index).copied();
    if !viewer.search_matches.is_empty() {
        let stride = (viewer.search_matches.len() / MAX_SCROLL_MARKS).max(1);
        for (index, line) in viewer.search_matches.iter().enumerate() {
            if index % stride != 0 && current_match != Some(*line) {
                continue;
            }
            let color = if current_match == Some(*line) {
                t().warning_text
            } else {
                yellow()
            };
            marks.push((
                mark_y(*line),
                color,
                format!("viewer.mark.search.{}", index),
            ));
        }
    }
    for diag in state.diagnostics_for(&viewer.path) {
        let line = (diag.line as usize).saturating_sub(1);
        let color = match diag.severity.as_str() {
            "error" => red(),
            "warning" => t().warning_text,
            _ => accent(),
        };
        marks.push((
            mark_y(line),
            color,
            format!("viewer.mark.diag.{}", diag.line),
        ));
        if marks.len() >= MAX_SCROLL_MARKS * 2 {
            break;
        }
    }
    for (y, color, key) in marks {
        overlays.push(
            row()
                .key(key)
                .size(Size::Fixed(3.0), Size::Fixed(3.0))
                .radius(RADIUS_XXS)
                .fill(color)
                .absolute(width + minimap_w - 10.5, y),
        );
    }
    if minimap_w > 0.0 {
        let first_row = (scroll_top / row_h).floor().max(0.0) as usize;
        let visible_rows = (view_h / row_h).ceil() as usize;
        overlays.push(super::viewer_minimap::minimap_overlay(
            state,
            &viewer.lines,
            (width, 8.0),
            view_h,
            (first_row, visible_rows, total_rows),
        ));
    }
    if max_scroll > 0.0 {
        // Sleek thumb in the 12px lane at the right edge, over the row track (`py-2` body).
        let thumb_h = thumb_len(view_h, view_h, total_h);
        let thumb_y = (view_h - thumb_h) * (scroll_top / max_scroll);
        overlays.push(scroll_thumb(
            ScrollThumb::Sleek,
            // At the pane's edge: a minimap must not split the text from its scrollbar.
            width + minimap_w - 12.0,
            8.0,
            view_h,
            thumb_h,
            thumb_y,
        ));
    }
    if let Some((x, y)) = caret_anchor {
        if let Some(view) = state.editor_lsp_menu() {
            overlays.push(lsp_menu_popup(&view, width, x, y));
        } else if let Some(view) = state.editor_completion() {
            overlays.push(completion_popup(&view, width, x, y));
        } else if let Some(signature) = state.editor_signature() {
            overlays.push(signature_popup(signature, width, x, y));
        } else if let Some(hover) = state.editor_hover() {
            overlays.push(hover_popup(hover, width, x, y));
        }
    }
    if !wrap {
        let widest = viewer
            .lines
            .iter()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        let content_w = 50.0 + widest as f32 * mono_width("M", font_size);
        if content_w > width - 16.0 {
            let inner = col()
                .size(Size::Fixed(content_w), Size::Fixed(body_h))
                .children(children);
            let scroller = col()
                .key("viewer.hscroll")
                .scroll_x()
                .scroll_content_width(content_w)
                .size(Size::Fixed(width), Size::Fixed(body_h))
                .clip()
                .child(inner);
            return col()
                .size(Size::Grow(1.0), Size::Fixed(body_h))
                .padding(edges(0.0, 8.0, 0.0, 8.0))
                .child(scroller)
                .children(overlays);
        }
    }
    // The rows are clipped to the body so a long file cannot paint under the footer (and, with
    // a minimap, stop at the code width); popups stay outside the clip.
    let rows = col()
        .size(
            if minimap_w > 0.0 {
                Size::Fixed(width)
            } else {
                Size::Grow(1.0)
            },
            Size::Fixed((body_h - 16.0).max(0.0)),
        )
        .clip()
        .children(children);
    col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .padding(edges(0.0, 8.0, 0.0, 8.0))
        .child(rows)
        .children(overlays)
}

/// Where one wrapped row sits inside its line.
#[derive(Clone, Copy)]
struct RowGeom<'a> {
    chunk: &'a str,
    chunk_range: (usize, usize),
    last_chunk: bool,
    line_index: usize,
    line_chars: usize,
    font_size: f32,
}

/// Selection highlight and caret of the editor on one wrapped row. `chunk_range` is the row's
/// character range inside its line; positions use the same mono measure the click mapping does.
fn editor_row_marks(
    mut line_row: El,
    geom: RowGeom<'_>,
    marks: &crate::state::EditorMarks,
    decor: &crate::state::EditorDecor,
) -> El {
    let RowGeom {
        chunk,
        chunk_range,
        last_chunk,
        line_index,
        line_chars,
        font_size,
    } = geom;
    let x_at = |col: usize| -> f32 {
        let upto: String = chunk
            .chars()
            .take(col.saturating_sub(chunk_range.0))
            .collect();
        40.0 + mono_width(&upto, font_size)
    };
    // Search matches, then the bracket pair, behind the selection and the text.
    for span in decor.matches.iter().filter(|m| m.line == line_index) {
        let (a, b) = (span.from.max(chunk_range.0), span.to.min(chunk_range.1));
        if a < b {
            let (left, right) = (x_at(a), x_at(b));
            let mut mark = row()
                .size(Size::Fixed((right - left).max(2.0)), Size::Fixed(18.0))
                .radius(RADIUS_XXS)
                .fill(if span.current {
                    t().warning_text.alpha(110)
                } else {
                    t().warning_text.alpha(60)
                })
                .absolute(left, 1.0);
            if span.current {
                mark = mark.border(t().warning_text, 1.0);
            }
            line_row = line_row.child(mark);
        }
    }
    if let Some((open, close)) = marks.brackets {
        for (line, col) in [open, close] {
            if line == line_index && col >= chunk_range.0 && col < chunk_range.1 {
                line_row = line_row.child(
                    row()
                        .size(
                            Size::Fixed(mono_width("m", font_size).max(7.0)),
                            Size::Fixed(18.0),
                        )
                        .radius(RADIUS_XXS)
                        .border(fg_u8(ALPHA_SECONDARY), 1.0)
                        .absolute(x_at(col), 1.0),
                );
            }
        }
    }
    for span in decor.block_rows.iter().filter(|m| m.line == line_index) {
        let (a, b) = (span.from.max(chunk_range.0), span.to.min(chunk_range.1));
        let (left, right) = (x_at(a.min(chunk_range.1)), x_at(b.max(a)));
        line_row = line_row.child(
            row()
                .size(
                    Size::Fixed((right - left).max(mono_width("m", font_size) * 0.6)),
                    Size::Fixed(20.0),
                )
                .fill(selection_fill())
                .absolute(left, 0.0),
        );
    }
    if let Some(((l1, c1), (l2, c2))) = marks.selection
        && (l1..=l2).contains(&line_index)
    {
        let from = if line_index == l1 { c1 } else { 0 };
        let to = if line_index == l2 { c2 } else { line_chars };
        let a = from.max(chunk_range.0);
        let b = to.min(chunk_range.1);
        let continues = line_index < l2 && last_chunk;
        if a < b || (continues && from <= chunk_range.1) {
            let left = x_at(a.min(chunk_range.1));
            let right = x_at(b.max(a)) + if continues { 6.0 } else { 0.0 };
            line_row = line_row.child(
                row()
                    .size(Size::Fixed((right - left).max(2.0)), Size::Fixed(20.0))
                    .fill(selection_fill())
                    .absolute(left, 0.0),
            );
        }
    }
    for (_, selection) in marks.extra.iter() {
        if let Some(((l1, c1), (l2, c2))) = *selection
            && (l1..=l2).contains(&line_index)
        {
            let from = if line_index == l1 { c1 } else { 0 };
            let to = if line_index == l2 { c2 } else { line_chars };
            let a = from.max(chunk_range.0);
            let b = to.min(chunk_range.1);
            let continues = line_index < l2 && last_chunk;
            if a < b || (continues && from <= chunk_range.1) {
                let left = x_at(a.min(chunk_range.1));
                let right = x_at(b.max(a)) + if continues { 6.0 } else { 0.0 };
                line_row = line_row.child(
                    row()
                        .size(Size::Fixed((right - left).max(2.0)), Size::Fixed(20.0))
                        .fill(selection_fill())
                        .absolute(left, 0.0),
                );
            }
        }
    }
    for (extra_caret, _) in marks.extra.iter() {
        let (caret_line, caret_col) = *extra_caret;
        if caret_line == line_index
            && caret_col >= chunk_range.0
            && (caret_col < chunk_range.1 || (last_chunk && caret_col <= chunk_range.1))
        {
            line_row = line_row.child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(16.0))
                    .fill(fg_text())
                    .absolute(x_at(caret_col), 2.0)
                    .blink(),
            );
        }
    }
    for span in decor.squiggles.iter().filter(|m| m.line == line_index) {
        let (a, b) = (span.from.max(chunk_range.0), span.to.min(chunk_range.1));
        if a < b {
            for bar in squiggle(x_at(a), x_at(b), severity_color(span.severity)) {
                line_row = line_row.child(bar);
            }
        }
    }
    let (caret_line, caret_col) = marks.caret;
    if marks.block_caret
        && caret_line == line_index
        && caret_col >= chunk_range.0
        && caret_col < chunk_range.1
    {
        // Vim's Normal and Visual modes: a block over the character.
        let width = mono_width(
            &chunk
                .chars()
                .nth(caret_col - chunk_range.0)
                .map_or_else(|| "m".to_owned(), |c| c.to_string()),
            13.0,
        )
        .max(7.0);
        return line_row.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(18.0))
                .fill(fg_text().alpha(150))
                .absolute(x_at(caret_col), 1.0)
                .blink(),
        );
    }
    if caret_line == line_index
        && caret_col >= chunk_range.0
        && (caret_col < chunk_range.1 || (last_chunk && caret_col <= chunk_range.1))
    {
        line_row = line_row.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(16.0))
                .fill(fg_text())
                .absolute(x_at(caret_col), 2.0)
                .blink(),
        );
    }
    line_row
}
