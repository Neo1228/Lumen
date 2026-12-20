//! Inline terminal images: streaming parsers for the iTerm2 OSC 1337 `File=` protocol and the
//! Kitty graphics APC `G` protocol (direct base64 transmit + display, chunked transfers and
//! stored-image placements). Payloads stay PNG/JPEG bytes; decoding happens in the UI layer.

use std::collections::HashMap;

use super::sixel;

/// Limit on one image payload (decoded bytes).
pub(crate) const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// Limit on buffered partial escape sequence bytes.
const MAX_PENDING: usize = 16 * 1024 * 1024;

/// Image wire format inside the payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    /// Raw non-premultiplied RGBA pixels of this size (decoded Sixel graphics).
    Rgba {
        width: u32,
        height: u32,
    },
}

/// One decoded-protocol image ready to rasterize into cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineImage {
    /// Protocol image id (Kitty `i=`, or a generated increasing id for iTerm2).
    pub id: u32,
    pub format: ImageFormat,
    pub data: Vec<u8>,
    /// Requested cell columns (`width=N` / `c=`, or `None` for pixel/natural size).
    pub cols: Option<u16>,
    /// Requested cell rows (`height=N` / `r=`, or `None`).
    pub rows: Option<u16>,
}

fn decode_base64(input: &[u8]) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0u8;
    let mut padding = 0usize;
    for &byte in input {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return None;
        }
        let val = value(byte)?;
        buffer = (buffer << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
        if out.len() > MAX_IMAGE_BYTES {
            return None;
        }
    }
    Some(out)
}

fn sniff_format(data: &[u8]) -> Option<ImageFormat> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if data.starts_with(&[0xFF, 0xD8]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// A size in cells. Pixel (`300px`), percent (`50%`) and `auto` sizes are not cell counts: they
/// leave the size to the picture's own.
fn parse_cells(value: &str) -> Option<u16> {
    let number: u32 = value.trim().parse().ok()?;
    (number > 0).then_some(number.min(1000) as u16)
}

impl InlineImage {
    /// Width and height in pixels, read from the PNG header or the JPEG frame header.
    #[must_use]
    pub fn pixel_size(&self) -> Option<(u32, u32)> {
        let data = self.data.as_slice();
        match self.format {
            ImageFormat::Png => {
                let ihdr = data.get(16..24)?;
                let w = u32::from_be_bytes([ihdr[0], ihdr[1], ihdr[2], ihdr[3]]);
                let h = u32::from_be_bytes([ihdr[4], ihdr[5], ihdr[6], ihdr[7]]);
                (w > 0 && h > 0).then_some((w, h))
            }
            ImageFormat::Rgba { width, height } => Some((width, height)),
            ImageFormat::Jpeg => {
                let mut at = 2;
                while at + 4 <= data.len() {
                    if data[at] != 0xFF {
                        at += 1;
                        continue;
                    }
                    let marker = data[at + 1];
                    if marker == 0xFF {
                        at += 1;
                        continue;
                    }
                    if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
                        at += 2;
                        continue;
                    }
                    let len = usize::from(u16::from_be_bytes([data[at + 2], data[at + 3]]));
                    let is_frame =
                        matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
                    if is_frame {
                        let frame = data.get(at + 5..at + 9)?;
                        let h = u32::from(u16::from_be_bytes([frame[0], frame[1]]));
                        let w = u32::from(u16::from_be_bytes([frame[2], frame[3]]));
                        return (w > 0 && h > 0).then_some((w, h));
                    }
                    at += 2 + len.max(2);
                }
                None
            }
        }
    }

    /// Cells the picture covers on screen when a cell is `cell_w` x `cell_h` pixels: the
    /// requested size, or the natural size (the missing side follows the picture's shape).
    #[must_use]
    pub fn cell_span(&self, cell_w: f32, cell_h: f32) -> (u16, u16) {
        let (px_w, px_h) = self
            .pixel_size()
            .map_or((cell_w, cell_h), |(w, h)| (w as f32, h as f32));
        let aspect = px_h / px_w.max(1.0);
        let (cell_w, cell_h) = (cell_w.max(1.0), cell_h.max(1.0));
        let natural_cols = (px_w / cell_w).ceil().max(1.0);
        let natural_rows = (px_h / cell_h).ceil().max(1.0);
        let (cols, rows) = match (self.cols, self.rows) {
            (Some(c), Some(r)) => (f32::from(c), f32::from(r)),
            (Some(c), None) => {
                let c = f32::from(c);
                (c, (c * cell_w * aspect / cell_h).ceil().max(1.0))
            }
            (None, Some(r)) => {
                let r = f32::from(r);
                ((r * cell_h / aspect.max(0.001) / cell_w).ceil().max(1.0), r)
            }
            (None, None) => (natural_cols, natural_rows),
        };
        (cols.min(1000.0) as u16, rows.min(1000.0) as u16)
    }
}

/// Format, accumulated payload and the declared width and height of a chunked transmission.
type PendingChunks = (ImageFormat, Vec<u8>, Option<u16>, Option<u16>);

/// Incremental scanner over arbitrary PTY chunks.
#[derive(Default)]
pub(crate) struct ImageScanner {
    pending: Vec<u8>,
    stored: HashMap<u32, InlineImage>,
    chunks: HashMap<u32, PendingChunks>,
    next_id: u32,
}

impl ImageScanner {
    pub(crate) fn new() -> Self {
        Self {
            next_id: 1,
            ..Self::default()
        }
    }

    fn fresh_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    /// Buffered partial-sequence bytes (for anchor offset calculation).
    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Consume `bytes`, returning every image completed by this chunk with the index in the
    /// combined (previous pending + bytes) buffer just past its terminator.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Vec<(usize, InlineImage)> {
        let mut buf = std::mem::take(&mut self.pending);
        buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut consumed = 0usize;
        loop {
            let rest = &buf[consumed..];
            let osc = find(rest, b"\x1b]1337;");
            let kitty = find(rest, b"\x1b_G");
            let sixel = find_sixel(rest);
            let first = [(osc, 0u8), (kitty, 1u8), (sixel, 2u8)]
                .into_iter()
                .filter_map(|(at, kind)| at.map(|at| (at, kind)))
                .min_by_key(|(at, _)| *at);
            let Some((start, kind)) = first else {
                consumed += rest.len().saturating_sub(5);
                break;
            };
            if kind == 2 {
                // `ESC P`, parameters, `q`, then the data up to the string terminator.
                let after_prefix = start + 2;
                let Some(q) = rest[after_prefix..].iter().position(|b| *b == b'q') else {
                    consumed += start;
                    break;
                };
                let data_start = after_prefix + q + 1;
                let Some(end) = find(&rest[data_start..], b"\x1b\\") else {
                    consumed += start;
                    break;
                };
                let body = rest[data_start..data_start + end].to_vec();
                consumed += data_start + end + 2;
                if let Some(image) = self.parse_sixel(&body) {
                    out.push((consumed, image));
                }
                if buf.len() - consumed > MAX_PENDING {
                    consumed = buf.len();
                    break;
                }
                continue;
            }
            let after_prefix = start
                + if kind == 0 {
                    b"\x1b]1337;".len()
                } else {
                    b"\x1b_G".len()
                };
            if kind == 0 {
                let Some(end) = osc_end(&rest[after_prefix..]) else {
                    consumed += start;
                    break;
                };
                let body = rest[after_prefix..after_prefix + end].to_vec();
                let terminator = osc_terminator_len(&rest[after_prefix + end..]);
                consumed += after_prefix + end + terminator;
                if let Some(image) = self.parse_iterm(&body) {
                    out.push((consumed, image));
                }
            } else {
                let Some(end) = find(&rest[after_prefix..], b"\x1b\\") else {
                    consumed += start;
                    break;
                };
                let body = rest[after_prefix..after_prefix + end].to_vec();
                consumed += after_prefix + end + 2;
                if let Some(image) = self.parse_kitty(&body) {
                    out.push((consumed, image));
                }
            }
            if buf.len() - consumed > MAX_PENDING {
                consumed = buf.len();
                break;
            }
        }
        let remainder = &buf[consumed..];
        if remainder.len() > MAX_PENDING {
            self.pending.clear();
        } else {
            self.pending = remainder.to_vec();
        }
        out
    }

    fn parse_sixel(&mut self, body: &[u8]) -> Option<InlineImage> {
        let sixel = sixel::decode(body)?;
        let id = self.fresh_id();
        Some(InlineImage {
            id,
            format: ImageFormat::Rgba {
                width: sixel.width,
                height: sixel.height,
            },
            data: sixel.rgba,
            cols: None,
            rows: None,
        })
    }

    fn parse_iterm(&mut self, body: &[u8]) -> Option<InlineImage> {
        let text = std::str::from_utf8(body).ok()?;
        let args = text.strip_prefix("File=")?;
        let (header, payload) = args.split_once(':')?;
        let mut inline = false;
        let mut cols = None;
        let mut rows = None;
        for field in header.split(';') {
            let Some((key, value)) = field.split_once('=') else {
                continue;
            };
            match key {
                "inline" => inline = value == "1",
                "width" => cols = parse_cells(value),
                "height" => rows = parse_cells(value),
                _ => {}
            }
        }
        if !inline {
            return None;
        }
        let data = decode_base64(payload.as_bytes())?;
        let format = sniff_format(&data)?;
        let id = self.fresh_id();
        Some(InlineImage {
            id,
            format,
            data,
            cols,
            rows,
        })
    }

    fn parse_kitty(&mut self, body: &[u8]) -> Option<InlineImage> {
        let text = std::str::from_utf8(body).ok()?;
        let (controls, payload) = match text.split_once(':') {
            Some((controls, payload)) => (controls, payload),
            None => (text, ""),
        };
        let mut action = 'T';
        let mut format_code: Option<u32> = None;
        let mut transfer = 'd';
        let mut id: u32 = 0;
        let mut more = false;
        let mut cols = None;
        let mut rows = None;
        for field in controls.split(',') {
            let Some((key, value)) = field.split_once('=') else {
                continue;
            };
            match key {
                "a" => action = value.chars().next().unwrap_or('T'),
                "f" => format_code = value.parse().ok(),
                "t" => transfer = value.chars().next().unwrap_or('d'),
                "i" => id = value.parse().unwrap_or(0),
                "m" => more = value == "1",
                "c" => cols = parse_cells(value),
                "r" => rows = parse_cells(value),
                _ => {}
            }
        }
        if transfer != 'd' {
            return None;
        }
        let format = match format_code {
            Some(100) => ImageFormat::Jpeg,
            Some(32) => ImageFormat::Png,
            Some(_) => return None,
            None => ImageFormat::Png,
        };
        if id == 0 && self.chunks.len() == 1 {
            id = *self.chunks.keys().next().unwrap_or(&0);
        }
        if more {
            let slot = self
                .chunks
                .entry(id)
                .or_insert_with(|| (format, Vec::new(), cols, rows));
            let decoded = decode_base64(payload.as_bytes())?;
            if slot.1.len() + decoded.len() > MAX_IMAGE_BYTES {
                self.chunks.remove(&id);
                return None;
            }
            slot.1.extend_from_slice(&decoded);
            if slot.2.is_none() {
                slot.2 = cols;
            }
            if slot.3.is_none() {
                slot.3 = rows;
            }
            return None;
        }
        let data = if let Some((chunk_format, mut data, chunk_cols, chunk_rows)) =
            self.chunks.remove(&id)
        {
            let tail = decode_base64(payload.as_bytes())?;
            if data.len() + tail.len() > MAX_IMAGE_BYTES {
                return None;
            }
            data.extend_from_slice(&tail);
            if cols.is_none() {
                cols = chunk_cols;
            }
            if rows.is_none() {
                rows = chunk_rows;
            }
            let _ = chunk_format;
            data
        } else if payload.is_empty() {
            Vec::new()
        } else {
            decode_base64(payload.as_bytes())?
        };
        match action {
            'd' => {
                self.stored.remove(&id);
                None
            }
            't' => {
                let format = sniff_format(&data).unwrap_or(format);
                let image = InlineImage {
                    id: if id == 0 { self.fresh_id() } else { id },
                    format,
                    data,
                    cols,
                    rows,
                };
                self.stored.insert(image.id, image);
                None
            }
            'T' => {
                let format = sniff_format(&data).unwrap_or(format);
                let image = InlineImage {
                    id: if id == 0 { self.fresh_id() } else { id },
                    format,
                    data,
                    cols,
                    rows,
                };
                self.stored.insert(image.id, image.clone());
                Some(image)
            }
            'p' => {
                let stored = self.stored.get(&id)?.clone();
                Some(InlineImage {
                    cols: cols.or(stored.cols),
                    rows: rows.or(stored.rows),
                    ..stored
                })
            }
            _ => None,
        }
    }
}

/// Start of the next `ESC P <digits and ;> q` (a Sixel graphics string), skipping other DCS
/// strings such as terminal-capability queries.
fn find_sixel(haystack: &[u8]) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = find(&haystack[from..], b"\x1bP") {
        let start = from + at;
        let params = &haystack[start + 2..];
        let end = params
            .iter()
            .position(|b| !(b.is_ascii_digit() || *b == b';'))
            .unwrap_or(params.len());
        match params.get(end) {
            Some(b'q') => return Some(start),
            // The parameters are not finished yet: wait for more bytes.
            None => return Some(start),
            Some(_) => from = start + 2,
        }
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Offset of the end of an OSC body (BEL or ST, not included).
fn osc_end(body: &[u8]) -> Option<usize> {
    let mut index = 0;
    while index < body.len() {
        if body[index] == 0x07 {
            return Some(index);
        }
        if body[index] == 0x1b && body.get(index + 1) == Some(&b'\\') {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn osc_terminator_len(rest: &[u8]) -> usize {
    if rest.first() == Some(&0x07) { 1 } else { 2 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_png() -> Vec<u8> {
        b"\x89PNG\r\n\x1a\nfake-png-data".to_vec()
    }

    fn b64(data: &[u8]) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn iterm_sequence(data: &[u8], width: u32, height: u32) -> Vec<u8> {
        format!(
            "\x1b]1337;File=name=dGVzdA==;size={};inline=1;width={};height={}:{}\x07",
            data.len(),
            width,
            height,
            b64(data)
        )
        .into_bytes()
    }

    #[test]
    fn iterm2_osc_1337_inline_file_is_decoded_with_cells() {
        let png = tiny_png();
        let seq = iterm_sequence(&png, 4, 2);
        let mut scanner = ImageScanner::new();
        let images: Vec<InlineImage> = scanner.feed(&seq).into_iter().map(|(_, img)| img).collect();
        assert_eq!(images.len(), 1);
        let image = &images[0];
        assert_eq!(image.format, ImageFormat::Png);
        assert_eq!(image.data, png);
        assert_eq!(image.cols, Some(4));
        assert_eq!(image.rows, Some(2));
    }

    #[test]
    fn sequence_split_across_chunks_is_reassembled() {
        let png = tiny_png();
        let seq = iterm_sequence(&png, 3, 1);
        let mut scanner = ImageScanner::new();
        let mut images = Vec::new();
        for chunk in seq.chunks(7) {
            images.extend(scanner.feed(chunk).into_iter().map(|(_, img)| img));
        }
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].data, png);
    }

    #[test]
    fn non_inline_and_invalid_payloads_are_ignored() {
        let png = tiny_png();
        let not_inline = format!("\x1b]1337;File=inline=0:{};\x07", b64(&png));
        let bad = b"\x1b]1337;File=inline=1:!!!notbase64!!!\x07".to_vec();
        let mut scanner = ImageScanner::new();
        assert!(scanner.feed(not_inline.as_bytes()).is_empty());
        assert!(scanner.feed(&bad).is_empty());
        assert!(scanner.feed(b"plain text without images").is_empty());
    }

    fn kitty(controls: &str, data: &[u8]) -> Vec<u8> {
        format!("\x1b_G{}:{}\x1b\\", controls, b64(data)).into_bytes()
    }

    #[test]
    fn kitty_transmit_and_display_png_and_jpeg() {
        let png = tiny_png();
        let mut scanner = ImageScanner::new();
        let images: Vec<InlineImage> = scanner
            .feed(&kitty("a=T,f=32,i=7,c=3,r=2", &png))
            .into_iter()
            .map(|(_, img)| img)
            .collect();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].id, 7);
        assert_eq!(images[0].format, ImageFormat::Png);
        assert_eq!(images[0].cols, Some(3));
        assert_eq!(images[0].rows, Some(2));
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let images: Vec<InlineImage> = scanner
            .feed(&kitty("a=T,f=100,i=8", &jpeg))
            .into_iter()
            .map(|(_, img)| img)
            .collect();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].format, ImageFormat::Jpeg);
        assert_eq!(images[0].data, jpeg);
    }

    #[test]
    fn kitty_chunked_transfer_assembles_before_display() {
        let png = tiny_png();
        let encoded = b64(&png);
        let (first, second) = encoded.split_at(8);
        let mut scanner = ImageScanner::new();
        let chunk1 = format!("\x1b_Ga=T,f=32,i=9,m=1:{first}\x1b\\").into_bytes();
        assert!(scanner.feed(&chunk1).is_empty());
        let chunk2 = format!("\x1b_Gm=0:{second}\x1b\\").into_bytes();
        let images: Vec<InlineImage> = scanner
            .feed(&chunk2)
            .into_iter()
            .map(|(_, img)| img)
            .collect();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].data, png);
        assert_eq!(images[0].id, 9);
    }

    #[test]
    fn kitty_stored_image_can_be_placed_later_and_deleted() {
        let png = tiny_png();
        let mut scanner = ImageScanner::new();
        assert!(scanner.feed(&kitty("a=t,f=32,i=11", &png)).is_empty());
        let placed: Vec<InlineImage> = scanner
            .feed(b"\x1b_Ga=p,i=11,c=5,r=4\x1b\\")
            .into_iter()
            .map(|(_, img)| img)
            .collect();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].data, png);
        assert_eq!(placed[0].cols, Some(5));
        assert_eq!(placed[0].rows, Some(4));
        assert!(scanner.feed(b"\x1b_Ga=d,i=11\x1b\\").is_empty());
        assert!(scanner.feed(b"\x1b_Ga=p,i=11\x1b\\").is_empty());
    }

    #[test]
    fn pixel_sizes_come_from_the_image_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&40u32.to_be_bytes());
        png.extend_from_slice(&20u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        let image = |format, data: Vec<u8>, cols, rows| InlineImage {
            id: 1,
            format,
            data,
            cols,
            rows,
        };
        let png = image(ImageFormat::Png, png, None, None);
        assert_eq!(png.pixel_size(), Some((40, 20)));
        // SOI, APP0 (len 4), SOF0 (len 11) with height 30, width 60.
        let jpeg = vec![
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00,
            0x1E, 0x00, 0x3C, 0x01, 0x01, 0x11, 0x00,
        ];
        let jpeg = image(ImageFormat::Jpeg, jpeg, None, None);
        assert_eq!(jpeg.pixel_size(), Some((60, 30)));
        assert_eq!(
            image(ImageFormat::Jpeg, vec![0xFF, 0xD8], None, None).pixel_size(),
            None
        );
        assert_eq!(
            image(ImageFormat::Png, vec![1, 2, 3], None, None).pixel_size(),
            None
        );
        // A 40x20 picture in 8x16 cells covers 5 columns and 2 rows; a width of 10 cells
        // keeps the shape (80 px wide -> 40 px tall -> 3 rows).
        assert_eq!(png.cell_span(8.0, 16.0), (5, 2));
        let wide = InlineImage {
            cols: Some(10),
            ..png.clone()
        };
        assert_eq!(wide.cell_span(8.0, 16.0), (10, 3));
        let tall = InlineImage {
            rows: Some(4),
            ..png.clone()
        };
        assert_eq!(tall.cell_span(8.0, 16.0).1, 4);
        let both = InlineImage {
            cols: Some(3),
            rows: Some(7),
            ..png
        };
        assert_eq!(both.cell_span(8.0, 16.0), (3, 7));
    }

    #[test]
    fn pixel_and_percent_sizes_are_not_cell_counts() {
        assert_eq!(parse_cells("12"), Some(12));
        assert_eq!(parse_cells("300px"), None);
        assert_eq!(parse_cells("50%"), None);
        assert_eq!(parse_cells("auto"), None);
        assert_eq!(parse_cells("0"), None);
    }

    #[test]
    fn sixel_strings_become_rgba_images_and_other_dcs_are_left_alone() {
        let mut scanner = ImageScanner::new();
        let mut stream = b"\x1bP$qm\x1b\\".to_vec(); // a status-string query: not a picture
        stream.extend_from_slice(b"\x1bP0;1;0q#1;2;100;0;0#1~~\x1b\\tail");
        let found = scanner.feed(&stream);
        assert_eq!(found.len(), 1);
        let image = &found[0].1;
        assert_eq!(
            image.format,
            ImageFormat::Rgba {
                width: 2,
                height: 6
            }
        );
        assert_eq!(image.data.len(), 2 * 6 * 4);
        assert_eq!(&image.data[..4], &[255, 0, 0, 255]);
        assert_eq!(image.pixel_size(), Some((2, 6)));
        assert_eq!(
            found[0].0,
            stream.len() - 4,
            "the end index is just past the terminator"
        );
    }

    #[test]
    fn a_sixel_string_split_over_chunks_is_reassembled() {
        let mut scanner = ImageScanner::new();
        let whole = b"\x1bPq#0;2;0;0;100#0~~~\x1b\\";
        let mut images = Vec::new();
        for chunk in whole.chunks(3) {
            images.extend(scanner.feed(chunk));
        }
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].1.pixel_size(), Some((3, 6)));
    }
}
