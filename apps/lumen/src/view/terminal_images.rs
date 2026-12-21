//! Pictures a program drew into the terminal (iTerm2 `File=` and Kitty graphics): each one is
//! decoded once, kept in a small cache and drawn over the cells it covers.

use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;
use lumen_terminal::terminal::{ImageFormat, PlacedImage};

use crate::view::i18n::tr;
use crate::view::prelude::*;

/// Decoded pictures kept between frames.
const CACHE: usize = 16;

type Entry = ((u32, usize), Option<Arc<Image>>);

thread_local! {
    static DECODED: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

fn decode(placed: &PlacedImage) -> Option<Arc<Image>> {
    let key = (placed.image.id, placed.image.data.len());
    if let Some(found) = DECODED.with(|cache| {
        cache
            .borrow()
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, image)| image.clone())
    }) {
        return found;
    }
    let image = match placed.image.format {
        ImageFormat::Png => lumen_editor::image_decode::decode_png(&placed.image.data).ok(),
        ImageFormat::Jpeg => lumen_editor::image_decode::decode_jpeg(&placed.image.data).ok(),
        ImageFormat::Rgba { width, height } => {
            return cache_image(key, Image::new(width, height, placed.image.data.clone()));
        }
    }
    .and_then(|d| Image::new(d.width, d.height, d.rgba));
    cache_image(key, image)
}

fn cache_image(key: (u32, usize), image: Option<Arc<Image>>) -> Option<Arc<Image>> {
    DECODED.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.push((key, image.clone()));
        while cache.len() > CACHE {
            cache.remove(0);
        }
    });
    image
}

/// The element for one placed picture inside a grid of `grid_w` x `grid_h`, or `None` when the
/// bytes do not decode or nothing of it is inside the grid.
pub(super) fn inline_image_el(
    placed: &PlacedImage,
    index: usize,
    adv: f32,
    row_h: f32,
    grid_w: f32,
    grid_h: f32,
    key_prefix: &str,
) -> Option<El> {
    let image = decode(placed)?;
    let (cols, rows) = placed.image.cell_span(adv, row_h);
    let x = f32::from(placed.col) * adv;
    let y = f32::from(placed.row) * row_h;
    let (mut w, mut h) = (f32::from(cols) * adv, f32::from(rows) * row_h);
    // A picture wider or taller than what is left of the grid shrinks to fit, keeping its shape.
    let fit = ((grid_w - x) / w).min((grid_h - y) / h).min(1.0);
    if fit <= 0.0 {
        return None;
    }
    w *= fit;
    h *= fit;
    // Keep the picture's own proportions inside the box the cells give it.
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    let scale = (w / iw).min(h / ih);
    let (draw_w, draw_h) = (iw * scale, ih * scale);
    Some(
        El::image(image)
            .key(format!("{key_prefix}terminal.image.{index}"))
            .label(tr("terminal.inline_image"))
            .size(Size::Fixed(draw_w), Size::Fixed(draw_h))
            .absolute(x, y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_terminal::terminal::InlineImage;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let rgba = vec![200u8; (width * height * 4) as usize];
        lumen_editor::image_decode::encode_png(width, height, &rgba).unwrap_or_default()
    }

    fn placed(id: u32, data: Vec<u8>, cols: Option<u16>, rows: Option<u16>) -> PlacedImage {
        PlacedImage {
            row: 2,
            col: 3,
            image: InlineImage {
                id,
                format: ImageFormat::Png,
                data,
                cols,
                rows,
            },
        }
    }

    fn size_of(el: &El) -> (f32, f32) {
        match (el.style.width, el.style.height) {
            (Size::Fixed(w), Size::Fixed(h)) => (w, h),
            other => panic!("not fixed: {other:?}"),
        }
    }

    #[test]
    fn a_picture_covers_the_cells_it_asked_for() {
        let el = inline_image_el(
            &placed(7001, png(40, 20), Some(10), Some(2)),
            0,
            8.0,
            16.0,
            800.0,
            400.0,
            "",
        )
        .expect("element");
        // 10 x 2 cells = 80 x 32 px box; the 2:1 picture fills the width and keeps its shape.
        let (w, h) = size_of(&el);
        assert!(
            (w - 64.0).abs() < 0.01 && (h - 32.0).abs() < 0.01,
            "{w} x {h}"
        );
        assert_eq!(el.key.as_deref(), Some("terminal.image.0"));
    }

    #[test]
    fn a_picture_without_a_size_uses_its_natural_cells() {
        let el = inline_image_el(
            &placed(7002, png(40, 20), None, None),
            1,
            8.0,
            16.0,
            800.0,
            400.0,
            "p.",
        )
        .expect("element");
        let (w, h) = size_of(&el);
        assert!(
            (w - 40.0).abs() < 0.01 && (h - 20.0).abs() < 0.01,
            "{w} x {h}"
        );
        assert_eq!(el.key.as_deref(), Some("p.terminal.image.1"));
    }

    #[test]
    fn a_wide_picture_shrinks_to_the_grid() {
        let el = inline_image_el(
            &placed(7003, png(400, 100), None, None),
            0,
            8.0,
            16.0,
            200.0,
            400.0,
            "",
        )
        .expect("element");
        let (w, h) = size_of(&el);
        assert!(w <= 200.0 - 24.0 + 0.01, "{w}");
        assert!((w / h - 4.0).abs() < 0.05, "shape kept: {w} x {h}");
    }

    #[test]
    fn bytes_that_do_not_decode_or_fall_outside_draw_nothing() {
        assert!(
            inline_image_el(
                &placed(7004, vec![1, 2, 3], None, None),
                0,
                8.0,
                16.0,
                800.0,
                400.0,
                ""
            )
            .is_none()
        );
        let outside = PlacedImage {
            col: 200,
            ..placed(7005, png(8, 8), None, None)
        };
        assert!(inline_image_el(&outside, 0, 8.0, 16.0, 100.0, 400.0, "").is_none());
    }
}
