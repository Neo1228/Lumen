//! PDF pages through `hayro`.
//!
//! The limits: the file, the number of pages, what the streams and pictures unpack to
//! ([`crate::budget`]), the pixels of a drawn page, and the time of each step.

use std::sync::Arc;
use std::time::Duration;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::font::{FontData, FontQuery};
use hayro::hayro_interpret::hayro_cmap::CidFamily;
use hayro::hayro_syntax::{LoadPdfError, Pdf, PdfVersion};
use hayro::{RenderCache, RenderSettings};

use crate::fonts::face_with;
use crate::guard::guarded;
use crate::{Bitmap, Error, MAX_SIDE, budget};

/// Largest file read.
pub const MAX_PDF_BYTES: usize = 64 * 1024 * 1024;
const MAX_PAGES: usize = 10_000;
/// Pixels of one drawn page; a larger one is drawn smaller.
const MAX_PAGE_PIXELS: f32 = 16_000_000.0;
/// Longest side a page box may have, in points; the format's own limit is 14,400.
const MAX_PAGE_POINTS: f32 = 200_000.0;
const OPEN_LIMIT: Duration = Duration::from_secs(20);
const PAGE_LIMIT: Duration = Duration::from_secs(15);

/// The bytes of a file, shared between the worker and the drawings.
#[derive(Clone)]
struct Bytes(Arc<[u8]>);

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// A PDF that passed the checks; cheap to clone.
#[derive(Clone)]
pub struct PdfDocument {
    data: Bytes,
    pub pages: usize,
    pub title: Option<String>,
    pub version: &'static str,
    pub encrypted: bool,
}

impl std::fmt::Debug for PdfDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfDocument")
            .field("pages", &self.pages)
            .finish_non_exhaustive()
    }
}

/// One drawn page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfPage {
    pub bitmap: Arc<Bitmap>,
    /// Dots per inch of the bitmap: what was asked for, less for a page over the pixel limit.
    pub dpi: u32,
}

/// Check and read `data`.
pub fn load_pdf(data: Vec<u8>) -> Result<PdfDocument, Error> {
    guarded(OPEN_LIMIT, move || {
        if data.len() > MAX_PDF_BYTES {
            return Err(Error::TooLarge);
        }
        budget::check(&data)?;
        let encrypted = data.windows(8).any(|window| window == b"/Encrypt");
        let data = Bytes(data.into());
        let pdf = open(&data)?;
        let pages = pdf.pages().len();
        match pages {
            0 => return Err(Error::Broken),
            n if n > MAX_PAGES => return Err(Error::TooLarge),
            _ => {}
        }
        Ok(PdfDocument {
            pages,
            title: pdf.metadata().title.as_deref().and_then(text_string),
            version: version(pdf.version()),
            encrypted,
            data,
        })
    })
}

impl PdfDocument {
    /// Draw page `page` (from 1) on white paper at `dpi`.
    pub fn render(&self, page: usize, dpi: u32) -> Result<PdfPage, Error> {
        let document = self.clone();
        guarded(PAGE_LIMIT, move || draw(&document.data, page, dpi))
    }
}

fn open(data: &Bytes) -> Result<Pdf, Error> {
    Pdf::new(Arc::new(data.clone())).map_err(|err| match err {
        LoadPdfError::Decryption(_) => Error::Password,
        LoadPdfError::Invalid => Error::Broken,
    })
}

fn draw(data: &Bytes, page: usize, dpi: u32) -> Result<PdfPage, Error> {
    let pdf = open(data)?;
    let page = pdf
        .pages()
        .get(page.saturating_sub(1))
        .ok_or(Error::Broken)?;
    let (width, height) = page.render_dimensions();
    let (scale, width_px, height_px) = fit(width, height, dpi)?;
    let settings = hayro::PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let interpreter = InterpreterSettings {
        font_resolver: Arc::new(substitute_font),
        ..InterpreterSettings::default()
    };
    let pixmap = hayro::render(
        page,
        &RenderCache::new(),
        &interpreter,
        &RenderSettings::default(),
        &settings,
    );
    let (drawn_width, drawn_height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    if drawn_width > width_px || drawn_height > height_px {
        return Err(Error::Broken);
    }
    // The paper is opaque, so premultiplied and straight pixels are the same.
    Ok(PdfPage {
        bitmap: Arc::new(Bitmap {
            width: drawn_width,
            height: drawn_height,
            rgba: pixmap.data_as_u8_slice().to_vec(),
        }),
        dpi: (scale * 72.0).round().max(1.0) as u32,
    })
}

/// The scale a `width` by `height` point page is drawn at, and the pixel size it comes to.
fn fit(width: f32, height: f32, dpi: u32) -> Result<(f32, u32, u32), Error> {
    let usable = |side: f32| side.is_finite() && (1.0..=MAX_PAGE_POINTS).contains(&side);
    if !usable(width) || !usable(height) {
        return Err(Error::TooLarge);
    }
    let wanted = dpi as f32 / 72.0;
    let side = MAX_SIDE as f32 / width.max(height);
    let area = (MAX_PAGE_PIXELS / (width * height)).sqrt();
    let scale = wanted.min(side).min(area);
    let pixels = |points: f32| (points * scale).ceil().max(1.0) as u32;
    // A page so narrow that a side rounds away is not a page.
    if width * scale < 1.0 || height * scale < 1.0 {
        return Err(Error::TooLarge);
    }
    Ok((scale, pixels(width), pixels(height)))
}

/// A stand-in for a font the file names but does not carry: one of the 14 standard faces, or for
/// Chinese, Japanese and Korean text a face of Lumen's that has the script.
fn substitute_font(query: &FontQuery) -> Option<(FontData, u32)> {
    match query {
        FontQuery::Standard(font) => Some(font.get_font_data()),
        FontQuery::Fallback(font) => {
            let sample = font
                .character_collection
                .as_ref()
                .and_then(|collection| match collection.family {
                    CidFamily::AdobeKorea1 => Some('\u{d55c}'),
                    CidFamily::AdobeGB1 | CidFamily::AdobeCNS1 => Some('\u{4e2d}'),
                    CidFamily::AdobeJapan1 => Some('\u{3042}'),
                    _ => None,
                });
            sample
                .and_then(face_with)
                .or_else(|| Some(font.pick_standard_font().get_font_data()))
        }
    }
}

/// A PDF text string: UTF-16 with a byte order mark, else taken byte for byte.
fn text_string(raw: &[u8]) -> Option<String> {
    let text: String = match raw {
        [0xfe, 0xff, rest @ ..] => char::decode_utf16(
            rest.as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair)),
        )
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect(),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => raw.iter().copied().map(char::from).collect(),
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(200).collect())
}

fn version(version: PdfVersion) -> &'static str {
    match version {
        PdfVersion::Pdf10 => "1.0",
        PdfVersion::Pdf11 => "1.1",
        PdfVersion::Pdf12 => "1.2",
        PdfVersion::Pdf13 => "1.3",
        PdfVersion::Pdf14 => "1.4",
        PdfVersion::Pdf15 => "1.5",
        PdfVersion::Pdf16 => "1.6",
        PdfVersion::Pdf17 => "1.7",
        PdfVersion::Pdf20 => "2.0",
    }
}

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;
