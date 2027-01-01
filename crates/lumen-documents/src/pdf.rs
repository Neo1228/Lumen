//! PDF pages through `hayro`.
//!
//! Nothing here refuses a file for what is in it: each page is drawn or fails alone, under the
//! limits of the helper process ([`crate::helper`]).

use std::sync::Arc;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::font::{FontData, FontQuery};
use hayro::hayro_interpret::hayro_cmap::CidFamily;
use hayro::hayro_syntax::{LoadPdfError, Pdf, PdfVersion};
use hayro::{RenderCache, RenderSettings};

use crate::fonts::face_with;
use crate::wire::{Reply, Task};
use crate::{Bitmap, Cancel, Document, Error, MAX_SIDE, helper};

/// Largest file read.
pub const MAX_PDF_BYTES: usize = 256 * 1024 * 1024;
/// Pixels of one drawn page; a larger one is drawn smaller.
const MAX_PAGE_PIXELS: f32 = 16_000_000.0;
/// Longest side a page box may have, in points; the format's own limit is 14,400.
const MAX_PAGE_POINTS: f32 = 200_000.0;

/// A PDF that a helper could read; cheap to clone.
#[derive(Clone)]
pub struct PdfDocument {
    data: Arc<Document>,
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
///
/// # Errors
/// Why it cannot be shown.
pub fn load_pdf(data: Vec<u8>, cancel: &Cancel) -> Result<PdfDocument, Error> {
    let data = Arc::new(Document(data));
    let reply = helper::run(Task::PdfOpen, &data, cancel)?;
    let [pages, version, encrypted] = reply.numbers;
    Ok(PdfDocument {
        data,
        pages: pages as usize,
        title: (!reply.text.is_empty()).then_some(reply.text),
        version: VERSIONS.get(version as usize).map_or("", |known| known.1),
        encrypted: encrypted != 0,
    })
}

/// How large a page is to be drawn: at these dots per inch, and smaller where it would not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageSize {
    pub dpi: u32,
    /// Most pixels, at most [`MAX_SIDE`] each.
    pub width: u32,
    pub height: u32,
}

impl PageSize {
    /// Whatever the page, its longest side takes `side` pixels.
    #[must_use]
    pub const fn longest(side: u32) -> Self {
        Self {
            dpi: u32::MAX,
            width: side,
            height: side,
        }
    }
}

impl PdfDocument {
    /// Draw page `page` (from 1) on white paper.
    ///
    /// # Errors
    /// Why it cannot be shown.
    pub fn render(&self, page: usize, size: PageSize, cancel: &Cancel) -> Result<PdfPage, Error> {
        let page = u32::try_from(page).map_err(|_beyond| Error::Broken)?;
        let reply = helper::run(Task::PdfPage { page, size }, &self.data, cancel)?;
        Ok(PdfPage {
            bitmap: Arc::new(reply.bitmap.ok_or(Error::Broken)?),
            dpi: reply.numbers[0].max(1),
        })
    }
}

/// [`load_pdf`] in the helper: the pages, the place in [`VERSIONS`], whether it is encrypted,
/// and the title.
pub(crate) fn read(data: &Arc<Document>) -> Result<Reply, Error> {
    let pdf = open(data)?;
    let pages = match pdf.pages().len() {
        0 => return Err(Error::Broken),
        n => u32::try_from(n).map_err(|_beyond| Error::Broken)?,
    };
    let version = pdf.version();
    let version = VERSIONS.iter().position(|(known, _)| *known == version);
    let encrypted = data.0.windows(8).any(|window| window == b"/Encrypt");
    Ok(Reply {
        numbers: [
            pages,
            version.unwrap_or_default() as u32,
            u32::from(encrypted),
        ],
        text: pdf
            .metadata()
            .title
            .as_deref()
            .and_then(text_string)
            .unwrap_or_default(),
        bitmap: None,
    })
}

fn open(data: &Arc<Document>) -> Result<Pdf, Error> {
    Pdf::new(Arc::<Document>::clone(data)).map_err(|err| match err {
        LoadPdfError::Decryption(_) => Error::Password,
        LoadPdfError::Invalid => Error::Broken,
    })
}

/// [`PdfDocument::render`] in the helper: the dots per inch, and the picture.
pub(crate) fn draw(data: &Arc<Document>, page: u32, size: PageSize) -> Result<Reply, Error> {
    let pdf = open(data)?;
    let page = pdf
        .pages()
        .get((page as usize).saturating_sub(1))
        .ok_or(Error::Broken)?;
    let (width, height) = page.render_dimensions();
    let (scale, width_px, height_px) = fit(width, height, size)?;
    // The library rounds down; a thumbnail is one pixel wide at least.
    let at_least_one = |points: f32| scale.max(1.001 / points);
    let settings = hayro::PixmapSettings {
        x_scale: at_least_one(width),
        y_scale: at_least_one(height),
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
    Ok(Reply {
        numbers: [(scale * 72.0).round().max(1.0) as u32, 0, 0],
        bitmap: Some(Bitmap {
            width: drawn_width,
            height: drawn_height,
            rgba: pixmap.data_as_u8_slice().to_vec(),
        }),
        ..Reply::default()
    })
}

/// The scale a `width` by `height` point page is drawn at, and the pixel size it comes to.
fn fit(width: f32, height: f32, size: PageSize) -> Result<(f32, u32, u32), Error> {
    let usable = |side: f32| side.is_finite() && (1.0..=MAX_PAGE_POINTS).contains(&side);
    if !usable(width) || !usable(height) {
        return Err(Error::TooLarge);
    }
    let wanted = size.dpi as f32 / 72.0;
    let most = |pixels: u32| pixels.clamp(1, MAX_SIDE) as f32;
    let side = (most(size.width) / width).min(most(size.height) / height);
    let area = (MAX_PAGE_PIXELS / (width * height)).sqrt();
    let scale = wanted.min(side).min(area);
    let pixels = |points: f32| (points * scale).ceil().max(1.0) as u32;
    // A page so narrow that a side rounds away is not a page. Its thumbnail is a line.
    let thumbnail = size.dpi == u32::MAX;
    if !thumbnail && (width * scale < 1.0 || height * scale < 1.0) {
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

const VERSIONS: [(PdfVersion, &str); 9] = [
    (PdfVersion::Pdf10, "1.0"),
    (PdfVersion::Pdf11, "1.1"),
    (PdfVersion::Pdf12, "1.2"),
    (PdfVersion::Pdf13, "1.3"),
    (PdfVersion::Pdf14, "1.4"),
    (PdfVersion::Pdf15, "1.5"),
    (PdfVersion::Pdf16, "1.6"),
    (PdfVersion::Pdf17, "1.7"),
    (PdfVersion::Pdf20, "2.0"),
];

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;
