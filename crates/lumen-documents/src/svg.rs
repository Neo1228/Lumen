//! SVG documents through `usvg` and `resvg`.
//!
//! Only what is inside the document is drawn: a reference to a file or an address resolves to
//! nothing. Embedded pictures count against a pixel budget before they are decoded.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use usvg::{ImageHrefResolver, Options, Resolvers, Tree};

use crate::fonts::{LumenFonts, SANS};
use crate::wire::{Reply, Task};
use crate::{Bitmap, Cancel, Error, MAX_SIDE, chain, helper, tiles};

/// Largest document that is parsed.
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Deepest element nesting; the XML parser recurses once for each level.
const MAX_NESTING: usize = 256;
/// Pixels of one embedded picture, and of all of them together.
const MAX_IMAGE_PIXELS: u64 = 16_000_000;
const MAX_ALL_IMAGE_PIXELS: u64 = 48_000_000;

/// An SVG document that a helper could read; cheap to clone.
#[derive(Clone)]
pub struct SvgDocument {
    data: Arc<[u8]>,
    foreground: [u8; 3],
    size: (u32, u32),
}

impl std::fmt::Debug for SvgDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SvgDocument")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// Read `data` and draw it with the longest side `side`. `foreground` is what `currentColor`
/// means in a document that sets no colour.
///
/// # Errors
/// Why it cannot be shown.
pub fn load_svg(
    data: Vec<u8>,
    foreground: [u8; 3],
    side: u32,
    cancel: &Cancel,
) -> Result<(SvgDocument, Bitmap), Error> {
    let data: Arc<[u8]> = data.into();
    let reply = helper::run(Task::SvgOpen { foreground, side }, &data, cancel)?;
    let [width, height, _] = reply.numbers;
    let document = SvgDocument {
        data,
        foreground,
        size: (width, height),
    };
    Ok((document, reply.bitmap.ok_or(Error::Broken)?))
}

impl SvgDocument {
    /// The document's own size in whole pixels.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The whole document stretched to `width` by `height` pixels.
    ///
    /// # Errors
    /// Why it cannot be shown.
    pub fn render(&self, width: u32, height: u32, cancel: &Cancel) -> Result<Bitmap, Error> {
        let task = Task::SvgDraw {
            foreground: self.foreground,
            width,
            height,
        };
        helper::run(task, &self.data, cancel)?
            .bitmap
            .ok_or(Error::Broken)
    }
}

/// [`load_svg`] in the helper: the document's size, and the picture.
pub(crate) fn open(data: &[u8], foreground: [u8; 3], side: u32) -> Result<Reply, Error> {
    let tree = parse(data, foreground)?;
    let size = tree.size().to_int_size();
    let scale = side as f32 / size.width().max(size.height()).max(1) as f32;
    let side = |value: u32| (value as f32 * scale).round().max(1.0) as u32;
    Ok(Reply {
        numbers: [size.width(), size.height(), 0],
        bitmap: Some(paint(&tree, side(size.width()), side(size.height()))?),
        ..Reply::default()
    })
}

/// [`SvgDocument::render`] in the helper.
pub(crate) fn draw(
    data: &[u8],
    foreground: [u8; 3],
    width: u32,
    height: u32,
) -> Result<Reply, Error> {
    Ok(Reply {
        bitmap: Some(paint(&parse(data, foreground)?, width, height)?),
        ..Reply::default()
    })
}

fn parse(data: &[u8], foreground: [u8; 3]) -> Result<Tree, Error> {
    if data.len() > MAX_BYTES || nesting(data) > MAX_NESTING {
        return Err(Error::TooLarge);
    }
    let text = std::str::from_utf8(data).map_err(|_| Error::Broken)?;
    let sets_color = look_over(text)?;
    let pictures = AtomicU64::new(0);
    let over_budget = Arc::new(AtomicBool::new(false));
    let over = Arc::clone(&over_budget);
    let inner = ImageHrefResolver::default_data_resolver();
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: Box::new(move |mime, data, options, resolvers| {
                // `svgz` is off, and a gzip stream has no size until it is unpacked.
                if data.starts_with(&[0x1f, 0x8b]) {
                    return None;
                }
                match imagesize::blob_size(&data) {
                    Ok(size) => {
                        let pixels = (size.width as u64).saturating_mul(size.height as u64);
                        let total = pictures
                            .fetch_add(pixels.min(MAX_ALL_IMAGE_PIXELS), Ordering::SeqCst)
                            .saturating_add(pixels);
                        if pixels > MAX_IMAGE_PIXELS || total > MAX_ALL_IMAGE_PIXELS {
                            over.store(true, Ordering::SeqCst);
                            return None;
                        }
                    }
                    // Not a raster picture: a nested document.
                    Err(_) if nested_is_refused(&data) => {
                        over.store(true, Ordering::SeqCst);
                        return None;
                    }
                    Err(_) => {}
                }
                inner(mime, data, options, resolvers)
            }),
            // A path or an address: nothing outside the document is read.
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &LumenFonts,
    };
    let options = Options {
        font_family: SANS.to_owned(),
        style_sheet: (!sets_color).then(|| {
            let [r, g, b] = foreground;
            format!("svg {{ color: #{r:02x}{g:02x}{b:02x} }}")
        }),
        ..Options::default()
    };
    let tree = Tree::from_data(data, &options, &resolvers).map_err(|err| refusal(&err))?;
    if over_budget.load(Ordering::SeqCst) {
        return Err(Error::TooLarge);
    }
    Ok(tree)
}

fn paint(tree: &Tree, width: u32, height: u32) -> Result<Bitmap, Error> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(Error::TooLarge);
    }
    let size = tree.size();
    let scale = tiny_skia::Transform::from_scale(
        width as f32 / size.width(),
        height as f32 / size.height(),
    );
    if !tiles::fit(tree, scale) {
        return Err(Error::TooLarge);
    }
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(Error::TooLarge)?;
    resvg::render(tree, scale, &mut pixmap.as_mut());
    Ok(Bitmap {
        width,
        height,
        rgba: straight(&pixmap),
    })
}

fn straight(pixmap: &tiny_skia::Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect()
}

/// Whether the root element of `text` chooses a colour of its own, or why it is not drawn.
fn look_over(text: &str) -> Result<bool, Error> {
    let options = usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let document = usvg::roxmltree::Document::parse_with_options(text, options)
        .map_err(|err| refusal(&usvg::Error::ParsingFailed(err)))?;
    if chain::too_long(&document) {
        return Err(Error::TooLarge);
    }
    let root = document.root_element();
    Ok(root.attribute("color").is_some()
        || root.attribute("style").is_some_and(|style| {
            style
                .split(';')
                .any(|rule| rule.trim().starts_with("color"))
        }))
}

fn refusal(err: &usvg::Error) -> Error {
    match err {
        usvg::Error::ElementsLimitReached
        | usvg::Error::ParsingFailed(usvg::roxmltree::Error::NodesLimitReached) => Error::TooLarge,
        _ => Error::Broken,
    }
}

/// Whether a document inside the document is not to be parsed.
fn nested_is_refused(data: &[u8]) -> bool {
    nesting(data) > MAX_NESTING
        || std::str::from_utf8(data).is_ok_and(|text| look_over(text) == Err(Error::TooLarge))
}

/// The deepest element nesting of an XML text, counted without parsing it.
fn nesting(data: &[u8]) -> usize {
    let (mut depth, mut deepest, mut at) = (0_usize, 0_usize, 0_usize);
    while let Some(found) = data
        .get(at..)
        .and_then(|rest| rest.iter().position(|b| *b == b'<'))
    {
        let start = at + found;
        let rest = data.get(start..).unwrap_or_default();
        let skip_to = |end: &[u8]| {
            rest.windows(end.len())
                .position(|window| window == end)
                .map_or(data.len(), |offset| start + offset + end.len())
        };
        at = if rest.starts_with(b"<!--") {
            skip_to(b"-->")
        } else if rest.starts_with(b"<![CDATA[") {
            skip_to(b"]]>")
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            start + 2
        } else if rest.starts_with(b"<!") || rest.starts_with(b"<?") {
            start + 2
        } else {
            let end = tag_end(rest);
            if !rest.get(..end).is_some_and(|tag| tag.ends_with(b"/")) {
                depth += 1;
                deepest = deepest.max(depth);
            }
            start + end.max(1)
        };
    }
    deepest
}

/// Offset of the `>` that closes the tag at the start of `tag`, quoted values skipped.
fn tag_end(tag: &[u8]) -> usize {
    let mut quote = None;
    for (at, byte) in tag.iter().enumerate() {
        match quote {
            Some(open) if *byte == open => quote = None,
            Some(_) => {}
            None if matches!(byte, b'"' | b'\'') => quote = Some(*byte),
            None if *byte == b'>' => return at,
            None => {}
        }
    }
    tag.len()
}

#[cfg(test)]
#[path = "svg_tests.rs"]
mod tests;
