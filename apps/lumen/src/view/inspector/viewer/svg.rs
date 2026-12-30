//! SVG files rasterized for the viewer.

use super::*;
use crate::view::theme::{SPACE_LG, SPACE_XS};

/// Rasterized SVG viewer image keyed by path and a size + modification-time stamp, with the
/// document's own width and height.
pub(super) type SvgCacheEntry = (String, u64, u32, u32, Arc<Image>);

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

/// Largest SVG document the viewer rasterizes.
pub(super) const SVG_VIEWER_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Native SVG viewer body: rasterize the document with the icon pipeline's renderer and show it
/// with the same zoom controls as images. `None` when the file cannot be read or parsed.
pub(super) fn svg_viewer_body(state: &State, path: &str, width: f32, body_h: f32) -> Option<El> {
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
    let read = || String::from_utf8(std::fs::read(&full).ok()?).ok();
    let (base_w, base_h) = match &cached {
        Some((_, base_w, base_h)) => (*base_w, *base_h),
        None => lumen_render::svg_icon::document_dimensions(&read()?).unwrap_or((512, 512)),
    };
    let view = state.image_view();
    let bar_h = 34.0;
    let image_h = (body_h - bar_h).max(40.0);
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
    let image = match cached {
        Some((image, ..)) if image.width() == render_w && image.height() == render_h => image,
        _ => {
            let rgba = lumen_render::svg_icon::rasterize_colored(
                &read()?,
                render_w,
                render_h,
                crate::view::brand::BLACK,
            )?;
            let image = Image::new(render_w, render_h, unpremultiply(rgba))?;
            VIEWER_SVG.with(|cell| {
                *cell.borrow_mut() =
                    Some((path.to_owned(), hash, base_w, base_h, Arc::clone(&image)));
            });
            image
        }
    };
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
        .padding(Edges::xy(SPACE_LG, 0.0))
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

thread_local! {
    /// The last rasterized SVG shown in the viewer, so a repaint skips XML parsing and raster work.
    static VIEWER_SVG: RefCell<Option<SvgCacheEntry>> = const { RefCell::new(None) };
}
