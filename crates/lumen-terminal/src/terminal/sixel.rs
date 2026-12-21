//! Sixel graphics (`DCS q ... ST`): a decoder from the sixel data stream to RGBA pixels.
//!
//! The stream paints 6-pixel-tall columns. Colours are chosen with `#n` (select) or
//! `#n;2;r;g;b` (RGB, 0-100 %) and `#n;1;h;l;s` (HLS); `!n` repeats a column, `$` returns to the
//! left edge and `-` moves down one band. Pixels never painted stay transparent.

/// Largest picture decoded, in pixels per side.
const MAX_SIDE: usize = 4096;
/// Largest picture decoded, in total pixels.
const MAX_PIXELS: usize = 8 * 1024 * 1024;
const PALETTE: usize = 256;

/// Decoded pixels.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Sixel {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, non-premultiplied.
    pub rgba: Vec<u8>,
}

fn default_palette() -> Vec<[u8; 3]> {
    // The VT340 default colours.
    let base: [[u8; 3]; 16] = [
        [0, 0, 0],
        [51, 51, 204],
        [204, 33, 33],
        [51, 204, 51],
        [204, 51, 204],
        [51, 204, 204],
        [204, 204, 51],
        [135, 135, 135],
        [66, 66, 66],
        [84, 84, 153],
        [153, 66, 66],
        [84, 153, 84],
        [153, 84, 153],
        [84, 153, 153],
        [153, 153, 84],
        [204, 204, 204],
    ];
    let mut palette = vec![[0, 0, 0]; PALETTE];
    palette[..16].copy_from_slice(&base);
    palette
}

fn percent(value: u32) -> u8 {
    (value.min(100) * 255 / 100) as u8
}

/// HLS (hue 0-360 with 0 = blue, lightness and saturation in percent) to RGB.
fn hls(h: u32, l: u32, s: u32) -> [u8; 3] {
    let l = f32::from(u16::try_from(l.min(100)).unwrap_or(100)) / 100.0;
    let s = f32::from(u16::try_from(s.min(100)).unwrap_or(100)) / 100.0;
    // Sixel hue starts at blue; the usual formulas start at red, 240 degrees earlier.
    let hue = ((h % 360) as f32 + 240.0) % 360.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(r), byte(g), byte(b)]
}

/// Decode the data after `DCS params q` (up to, not including, the string terminator).
/// `None` for an empty or oversized picture.
pub(crate) fn decode(data: &[u8]) -> Option<Sixel> {
    let mut palette = default_palette();
    let mut color = 0usize;
    // Rows of pixels, grown a band at a time: each pixel is a palette index + 1 (0 = unpainted).
    let mut pixels: Vec<Vec<u16>> = Vec::new();
    let (mut x, mut band) = (0usize, 0usize);
    let mut width = 0usize;
    let mut at = 0;
    // Optional raster attributes `"Pan;Pad;Ph;Pv`: skipped (the picture grows to what is drawn).
    let number = |at: &mut usize| -> Option<u32> {
        let start = *at;
        let mut value = 0u32;
        while let Some(&digit) = data.get(*at).filter(|b| b.is_ascii_digit()) {
            value = value
                .saturating_mul(10)
                .saturating_add(u32::from(digit - b'0'));
            *at += 1;
        }
        (*at > start).then_some(value)
    };
    let paint = |pixels: &mut Vec<Vec<u16>>,
                 x: usize,
                 band: usize,
                 bits: u8,
                 color: usize,
                 count: usize|
     -> bool {
        if x + count > MAX_SIDE || (band + 1) * 6 > MAX_SIDE {
            return false;
        }
        while pixels.len() < (band + 1) * 6 {
            pixels.push(Vec::new());
        }
        for bit in 0..6 {
            if bits & (1 << bit) == 0 {
                continue;
            }
            let row = &mut pixels[band * 6 + bit];
            if row.len() < x + count {
                row.resize(x + count, 0);
            }
            for cell in &mut row[x..x + count] {
                *cell = (color + 1) as u16;
            }
        }
        true
    };
    while at < data.len() {
        match data[at] {
            b'"' => {
                at += 1;
                while data
                    .get(at)
                    .is_some_and(|b| b.is_ascii_digit() || *b == b';')
                {
                    at += 1;
                }
            }
            b'#' => {
                at += 1;
                let index = number(&mut at)? as usize;
                if index >= PALETTE {
                    return None;
                }
                if data.get(at) == Some(&b';') {
                    let mut args = Vec::new();
                    while data.get(at) == Some(&b';') {
                        at += 1;
                        args.push(number(&mut at).unwrap_or(0));
                    }
                    if let [kind, a, b, c, ..] = args[..] {
                        palette[index] = match kind {
                            2 => [percent(a), percent(b), percent(c)],
                            1 => hls(a, b, c),
                            _ => palette[index],
                        };
                    }
                }
                color = index;
            }
            b'!' => {
                at += 1;
                let count = number(&mut at)? as usize;
                let byte = *data.get(at)?;
                at += 1;
                if (0x3f..=0x7e).contains(&byte) {
                    if count > MAX_SIDE {
                        return None;
                    }
                    let count = count.max(1);
                    if !paint(&mut pixels, x, band, byte - 0x3f, color, count) {
                        return None;
                    }
                    x += count;
                    width = width.max(x);
                }
            }
            b'$' => {
                x = 0;
                at += 1;
            }
            b'-' => {
                x = 0;
                band += 1;
                at += 1;
            }
            byte @ 0x3f..=0x7e => {
                if !paint(&mut pixels, x, band, byte - 0x3f, color, 1) {
                    return None;
                }
                x += 1;
                width = width.max(x);
                at += 1;
            }
            _ => at += 1,
        }
    }
    let height = pixels
        .iter()
        .rposition(|row| row.iter().any(|&c| c != 0))
        .map_or(0, |last| last + 1);
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PIXELS {
        return None;
    }
    let mut rgba = vec![0u8; width * height * 4];
    for (y, row) in pixels.iter().take(height).enumerate() {
        for (px, &cell) in row.iter().enumerate() {
            if cell == 0 {
                continue;
            }
            let [r, g, b] = palette[usize::from(cell) - 1];
            let offset = (y * width + px) * 4;
            rgba[offset..offset + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    Some(Sixel {
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(image: &Sixel, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width + x) * 4) as usize;
        [
            image.rgba[at],
            image.rgba[at + 1],
            image.rgba[at + 2],
            image.rgba[at + 3],
        ]
    }

    #[test]
    fn a_column_paints_six_pixels_with_the_selected_colour() {
        // Colour 1 = pure red; `~` is all six bits; `?` none.
        let image = decode(b"#1;2;100;0;0#1~~?").expect("image");
        assert_eq!((image.width, image.height), (3, 6));
        assert_eq!(pixel(&image, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&image, 1, 5), [255, 0, 0, 255]);
        assert_eq!(
            pixel(&image, 2, 0),
            [0, 0, 0, 0],
            "an empty column stays transparent"
        );
    }

    #[test]
    fn bits_pick_rows_repeats_widen_and_bands_stack() {
        // `@` = bit 0 (top pixel only); `!4@` repeats it four times; `-` starts the next band.
        let image = decode(b"#2;2;0;100;0#2!4@-#2A").expect("image");
        assert_eq!(image.width, 4);
        assert_eq!(pixel(&image, 3, 0), [0, 255, 0, 255]);
        assert_eq!(pixel(&image, 0, 1), [0, 0, 0, 0]);
        // `A` = bit 1: second row of the second band.
        assert_eq!(image.height, 6 + 2);
        assert_eq!(pixel(&image, 0, 7), [0, 255, 0, 255]);
    }

    #[test]
    fn carriage_return_overlays_colours_in_one_band() {
        let image = decode(b"#1;2;100;0;0#1@$#2;2;0;0;100#2A").expect("image");
        assert_eq!(pixel(&image, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&image, 0, 1), [0, 0, 255, 255]);
    }

    #[test]
    fn hls_and_default_colours_work() {
        // Hue 0 in sixel is blue.
        let image = decode(b"#3;1;0;50;100#3@").expect("image");
        assert_eq!(pixel(&image, 0, 0), [0, 0, 255, 255]);
        let plain = decode(b"#2@").expect("default palette colour 2");
        assert_eq!(pixel(&plain, 0, 0), [204, 33, 33, 255]);
    }

    #[test]
    fn raster_attributes_and_junk_are_tolerated_and_limits_hold() {
        assert!(decode(b"\"1;1;4;6#0~").is_some());
        assert!(decode(b"").is_none());
        assert!(decode(b"#0?").is_none(), "nothing painted");
        assert!(decode(b"#999~").is_none(), "palette index out of range");
        assert!(decode(b"!99999~").is_none(), "wider than the limit");
        assert!(decode(b"~~\x01\x02~").is_some());
    }
}
