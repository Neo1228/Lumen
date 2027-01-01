//! SVG documents through `usvg` and `resvg`.
//!
//! Only what is inside the document is drawn: a reference to a file or an address resolves to
//! nothing. Embedded pictures count against a pixel budget before they are decoded.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use usvg::{ImageHrefResolver, Options, Resolvers, Tree};

use crate::fonts::{LumenFonts, SANS};
use crate::guard::guarded;
use crate::{Bitmap, Error, MAX_SIDE};

/// Largest document that is parsed.
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Deepest element nesting; the XML parser recurses once for each level.
const MAX_NESTING: usize = 256;
/// Pixels of one embedded picture, and of all of them together.
const MAX_IMAGE_PIXELS: u64 = 16_000_000;
const MAX_ALL_IMAGE_PIXELS: u64 = 48_000_000;
/// Pixels of one pattern tile at the size it is drawn.
const MAX_TILE_PIXELS: f32 = 16_000_000.0;
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// A parsed SVG document; cheap to clone.
#[derive(Clone, Debug)]
pub struct SvgDocument {
    tree: Arc<Tree>,
}

/// Parse `data`. `foreground` is what `currentColor` means in a document that sets no colour.
pub fn load_svg(data: Vec<u8>, foreground: [u8; 3]) -> Result<SvgDocument, Error> {
    guarded(TIME_LIMIT, move || parse(&data, Some(foreground)))
}

/// The parse itself, for callers already on a guarded thread.
pub(crate) fn parse(data: &[u8], foreground: Option<[u8; 3]>) -> Result<SvgDocument, Error> {
    if data.len() > MAX_BYTES || nesting(data) > MAX_NESTING {
        return Err(Error::TooLarge);
    }
    let text = std::str::from_utf8(data).map_err(|_| Error::Broken)?;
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
                    Err(_) if nesting(&data) > MAX_NESTING => return None,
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
        style_sheet: foreground
            .filter(|_| !sets_color(text))
            .map(|[r, g, b]| format!("svg {{ color: #{r:02x}{g:02x}{b:02x} }}")),
        ..Options::default()
    };
    let tree = Tree::from_data(data, &options, &resolvers).map_err(|err| match err {
        usvg::Error::ElementsLimitReached
        | usvg::Error::ParsingFailed(usvg::roxmltree::Error::NodesLimitReached) => Error::TooLarge,
        _ => Error::Broken,
    })?;
    if over_budget.load(Ordering::SeqCst) {
        return Err(Error::TooLarge);
    }
    Ok(SvgDocument {
        tree: Arc::new(tree),
    })
}

impl SvgDocument {
    /// The document's own size in whole pixels.
    pub fn size(&self) -> (u32, u32) {
        let size = self.tree.size().to_int_size();
        (size.width(), size.height())
    }

    /// The whole document stretched to `width` by `height` pixels.
    pub fn render(&self, width: u32, height: u32) -> Result<Bitmap, Error> {
        let document = self.clone();
        guarded(TIME_LIMIT, move || document.draw(width, height))
    }

    pub(crate) fn draw(&self, width: u32, height: u32) -> Result<Bitmap, Error> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(Error::TooLarge);
        }
        let size = self.tree.size();
        let (x, y) = (width as f32 / size.width(), height as f32 / size.height());
        let tiles_fit = self.tree.patterns().iter().all(|pattern| {
            let tile = pattern.rect();
            tile.width() * x * tile.height() * y <= MAX_TILE_PIXELS
        });
        if !tiles_fit {
            return Err(Error::TooLarge);
        }
        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(Error::TooLarge)?;
        resvg::render(
            &self.tree,
            tiny_skia::Transform::from_scale(x, y),
            &mut pixmap.as_mut(),
        );
        Ok(Bitmap {
            width,
            height,
            rgba: straight(&pixmap),
        })
    }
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

/// Whether the root element chooses a colour of its own.
fn sets_color(text: &str) -> bool {
    let options = usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    usvg::roxmltree::Document::parse_with_options(text, options).is_ok_and(|document| {
        let root = document.root_element();
        root.attribute("color").is_some()
            || root.attribute("style").is_some_and(|style| {
                style
                    .split(';')
                    .any(|rule| rule.trim().starts_with("color"))
            })
    })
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
