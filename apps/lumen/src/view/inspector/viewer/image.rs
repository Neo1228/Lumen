//! The viewer's decoded-image body: decode cache, transparency checker and tool row.

use super::*;
use crate::view::theme::{SPACE_MD, SPACE_XS};

/// Buffer address, length, content fingerprint, frame, rotation and the decoded image.
pub(super) type ImageCacheEntry = (usize, usize, u64, usize, u8, Arc<Image>);

thread_local! {
    /// The last decoded viewer image, keyed by buffer address/length, a content fingerprint,
    /// frame index and rotation, so a repaint does not decode the same frame again.
    pub(super) static VIEWER_IMAGE: RefCell<Option<ImageCacheEntry>> = const { RefCell::new(None) };
    /// The transparency checkerboard tile sized to the displayed picture.
    pub(super) static VIEWER_CHECKER: RefCell<Option<(u32, u32, Arc<Image>)>> = const { RefCell::new(None) };
}

pub(super) fn image_fingerprint(png: &[u8]) -> u64 {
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
pub(super) fn decode_image_bytes(state: &State) -> Option<Arc<Image>> {
    let (width, height, rgba) = state.viewer_image_display_rgba()?;
    Image::new(width, height, rgba)
}

/// Premultiplied RGBA from the SVG rasterizer to straight-alpha RGBA for the GPU image.
pub(in crate::view::inspector) fn unpremultiply(mut rgba: Vec<u8>) -> Vec<u8> {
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

pub(super) fn decoded_viewer_image(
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
pub(in crate::view::inspector) fn checker_image(width: f32, height: f32) -> Option<Arc<Image>> {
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
pub(in crate::view::inspector) const IMAGE_BAR_H: f32 = 28.0;

/// Height of one image control row (zoom/rotate tools and animation transport).
pub(in crate::view::inspector) const IMAGE_TOOL_H: f32 = 28.0;

/// Pane width from which the frame transport shares the image toolbar.
pub(super) const TRANSPORT_MERGE_W: f32 = 520.0;

/// One compact text button in the image control rows.
pub(in crate::view::inspector) fn image_tool(
    label: impl Into<String>,
    key: &str,
    active: bool,
) -> El {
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
pub(in crate::view::inspector) fn image_tool_icon(
    icon: &'static str,
    label: &str,
    key: &str,
) -> El {
    crate::view::widgets::press::Pressable::new(key, label)
        .frame(row())
        .size(Size::Fixed(26.0), Size::Fixed(24.0))
        .radius(RADIUS_XS)
        .center()
        .child(El::icon(icon, ICON_MD, muted()))
}

/// One row of image tool buttons.
pub(in crate::view::inspector) fn image_tool_row(state: &State, key: &str, buttons: Vec<El>) -> El {
    let mut row = row()
        .key(key)
        .size(Size::Grow(1.0), Size::Fixed(IMAGE_TOOL_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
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
pub(super) fn viewer_image_body(
    state: &State,
    path: &str,
    png: &[u8],
    width: f32,
    body_h: f32,
) -> Option<El> {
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
    // A wide pane carries the frame transport on the same toolbar.
    let merged = animated && width >= TRANSPORT_MERGE_W;
    let anim_h = if animated && !merged {
        IMAGE_TOOL_H + 1.0
    } else {
        0.0
    };
    let image_h = (body_h - tool_h - anim_h).max(40.0);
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
    let percent = (scale * 100.0).round() as u32;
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
        El::text(format!("{percent}%"), FS_TINY, fg_text()) // i18n-ignore
            .key("viewer.image.percent")
            .size(Size::Fixed(36.0), Size::Fixed(16.0)),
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
    let transport = animated.then(|| {
        let (play_icon, play_label) = if view.playing {
            (AppIcon::Pause, "inspector.viewer.image_pause")
        } else {
            (AppIcon::Play, "inspector.viewer.image_play")
        };
        let counter = format!("{} / {frame_count}", frame + 1); // i18n-ignore
        let counter_w = text_width_px(&counter, FS_TINY, true) + 16.0;
        let buttons = vec![
            image_tool_icon(
                icons::svg(AppIcon::ChevronLeft),
                &tr("inspector.viewer.image_prev"),
                "viewer.image.tool.prev",
            )
            .on_press(|s: &mut State| {
                s.image_frame_step(-1);
            }),
            image_tool_icon(
                icons::svg(play_icon),
                &tr(play_label),
                "viewer.image.tool.play",
            )
            .on_press(|s: &mut State| {
                s.image_frame_toggle_play();
            }),
            image_tool_icon(
                icons::svg(AppIcon::ChevronRight),
                &tr("inspector.viewer.image_next"),
                "viewer.image.tool.next",
            )
            .on_press(|s: &mut State| {
                s.image_frame_step(1);
            }),
        ];
        let group_w = 3.0 * 26.0 + counter_w + 3.0 * 4.0 + 16.0;
        let mut group = image_tool_row(state, "viewer.image.transport", buttons).child(
            El::mono(counter, FS_TINY, muted())
                .key("viewer.image.frame")
                .size(Size::Fixed(counter_w), Size::Fixed(16.0)),
        );
        if merged {
            group = group.width(Size::Fixed(group_w));
        }
        group
    });
    let mut all = zoom_buttons;
    let mut separate_transport = None;
    let tool_rows = if narrow_tools {
        separate_transport = transport;
        vec![
            image_tool_row(state, "viewer.image.tools", all),
            image_tool_row(state, "viewer.image.tools.actions", action_buttons),
        ]
    } else {
        all.extend(action_buttons);
        match transport {
            Some(group) if merged => all.push(group),
            other => separate_transport = other,
        }
        vec![image_tool_row(state, "viewer.image.tools", all)]
    };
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
    if let Some(transport) = separate_transport {
        body = body.child(transport).child(hairline(divider(), 1.0));
    }
    Some(body)
}
