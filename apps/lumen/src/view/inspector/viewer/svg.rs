//! SVG files shown in the viewer; `lumen_documents` draws them off the interface thread.

use super::*;
use crate::state::SvgSnapshot;
use crate::view::theme::{
    CONTROL_LARGE, FS_CAPTION, HAIRLINE, LINE_H_SMALL, RADIUS_XS, SPACE_MD, SPACE_XS, fg_text,
    muted,
};

/// Largest magnification of an SVG document.
pub(super) const SVG_MAX_SCALE: f32 = 16.0;

/// Longest side of an SVG raster; larger pictures are stretched from this.
pub(super) const SVG_MAX_RASTER: f32 = 2048.0;

/// Device pixels per logical pixel a raster is made for.
pub(super) const SVG_RASTER_DENSITY: f32 = 2.0;

/// Pixel size of the raster behind an SVG shown at `w` by `h` logical pixels.
pub(in crate::view) fn svg_raster_size(w: f32, h: f32) -> (u32, u32) {
    let density = (SVG_MAX_RASTER / w.max(h).max(1.0)).min(SVG_RASTER_DENSITY);
    let side = |value: f32| (value * density).round().clamp(1.0, SVG_MAX_RASTER) as u32;
    (side(w), side(h))
}

const BAR_H: f32 = CONTROL_LARGE;

/// SVG viewer body with the same zoom controls as images. `None` when there is no such file.
pub(super) fn svg_viewer_body(state: &State, path: &str, width: f32, body_h: f32) -> Option<El> {
    let color = fg_text();
    let document = state.viewer_svg(path, [color.r, color.g, color.b])?;
    let image_h = (body_h - BAR_H).max(40.0);
    let column = col()
        .key("viewer.svg")
        .size(Size::Grow(1.0), Size::Fixed(body_h));
    Some(match (document.size, document.error) {
        (None, Some(error)) => column.child(note(
            "viewer.svg.error",
            document_error_text(error),
            image_h,
        )),
        (None, None) => column.child(note(
            "viewer.svg.drawing",
            tr("viewer.document.drawing"),
            image_h,
        )),
        (Some(size), _) => picture(state, path, &document, size, width, image_h, column),
    })
}

fn note(key: &'static str, text: String, height: f32) -> El {
    row()
        .key(key)
        .size(Size::Grow(1.0), Size::Fixed(height))
        .align(Align::Center)
        .padding(Edges::xy(SPACE_MD, 0.0))
        .child(spacer())
        .child(El::text(text, FS_CAPTION, muted()).fit_content())
        .child(spacer())
}

fn picture(
    state: &State,
    path: &str,
    document: &SvgSnapshot,
    (base_w, base_h): (u32, u32),
    width: f32,
    image_h: f32,
    column: El,
) -> El {
    let failure = document
        .error
        .map(|error| failure_line(&document_error_text(error), width));
    let image_h = image_h - if failure.is_some() { FAILURE_H } else { 0.0 };
    let view = state.image_view();
    let avail_w = width.max(40.0);
    let avail_h = (image_h - 16.0).max(24.0);
    let (iw, ih) = (base_w.max(1) as f32, base_h.max(1) as f32);
    // A vector document has no native resolution, so Fit enlarges it to fill the pane.
    let fit = (avail_w / iw).min(avail_h / ih).clamp(0.01, SVG_MAX_SCALE);
    state.image_note_fit(fit);
    let scale = match view.zoom {
        crate::state::ImageZoom::Fit => fit,
        crate::state::ImageZoom::Actual => 1.0,
        crate::state::ImageZoom::Custom(value) => value.clamp(0.05, SVG_MAX_SCALE),
    };
    let (w, h) = ((iw * scale).max(1.0), (ih * scale).max(1.0));
    // Raster at the size on screen, so zooming stays sharp.
    let (render_w, render_h) = svg_raster_size(w, h);
    let image = state
        .svg_bitmap(&document.key, render_w, render_h)
        .and_then(|bitmap| document_image(&bitmap));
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
    if let Some(image) = image {
        canvas = canvas.child(
            El::image(image)
                .key("viewer.svg.bitmap")
                .enter(crate::view::widgets::enter::media_stage(&format!(
                    "viewer.svg.bitmap.{path}"
                )))
                .absolute(x, y)
                .size(Size::Fixed(w), Size::Fixed(h)),
        );
    }
    let percent = (scale * 100.0).round() as usize;
    let zoom = view.zoom;
    let tools = row()
        .key("viewer.svg.tools")
        .size(Size::Grow(1.0), Size::Fixed(BAR_H - HAIRLINE))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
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
                FS_CAPTION,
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
            El::text(format!("{percent}%"), FS_CAPTION, fg_text()) // i18n-ignore
                .key("viewer.svg.percent")
                .size(Size::Fixed(36.0), Size::Fixed(LINE_H_SMALL)),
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
    column.child(canvas).children(failure).child(tools)
}
