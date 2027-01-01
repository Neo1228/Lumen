//! The SVG file on screen: parsed and drawn by `lumen_documents` on the viewer worker.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_documents::{Bitmap, Error, SvgDocument};

use super::Request;
use crate::State;

/// Longest side of the first drawing, made with the parse so a picture shows at once; the view
/// then asks for the exact size.
const FIRST_SIDE: f32 = 1024.0;
/// A parsed document and its first drawing.
pub(crate) type Loaded = (SvgDocument, FirstDrawing);
/// The pixel size of a drawing and the drawing.
pub(crate) type FirstDrawing = ((u32, u32), Result<Bitmap, Error>);
/// Largest SVG file read for the picture.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// A drawing and the pixel size it was asked for.
type Drawn = ((u32, u32), Result<Arc<Bitmap>, Error>);

#[derive(Default)]
pub(crate) struct SvgUi {
    /// Path, file stamp and foreground colour of what is held.
    key: String,
    document: Option<Result<SvgDocument, Error>>,
    raster: Option<Drawn>,
}

impl SvgUi {
    fn load_wanted(&self, key: &str) -> bool {
        self.key != key || self.document.is_none()
    }

    pub(super) fn has_document(&self, key: &str) -> bool {
        !self.load_wanted(key)
    }

    pub(super) fn has_raster(&self, key: &str, size: (u32, u32)) -> bool {
        self.key == key && self.raster.as_ref().is_some_and(|(held, _)| *held == size)
    }

    pub(super) fn document(&self, key: &str) -> Option<SvgDocument> {
        let document = self.document.as_ref().filter(|_| self.key == key)?;
        document.as_ref().ok().cloned()
    }

    pub(super) fn set_document(&mut self, key: String, loaded: Result<Loaded, Error>) {
        let (document, raster) = match loaded {
            Ok((document, (size, raster))) => (Ok(document), Some((size, raster.map(Arc::new)))),
            Err(error) => (Err(error), None),
        };
        *self = Self {
            key,
            document: Some(document),
            raster,
        };
    }

    pub(super) fn set_raster(
        &mut self,
        key: &str,
        size: (u32, u32),
        raster: Result<Bitmap, Error>,
    ) {
        if self.key == key {
            self.raster = Some((size, raster.map(Arc::new)));
        }
    }
}

pub(super) fn load(path: &Path, foreground: [u8; 3]) -> Result<Loaded, Error> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut data))
        .map_err(|_unreadable| Error::Broken)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    let document = lumen_documents::load_svg(data, foreground)?;
    let (width, height) = document.size();
    let scale = FIRST_SIDE / width.max(height).max(1) as f32;
    let side = |value: u32| (value as f32 * scale).round().max(1.0) as u32;
    let size = (side(width), side(height));
    let raster = document.render(size.0, size.1);
    Ok((document, (size, raster)))
}

/// What the viewer knows about the SVG file on screen.
#[derive(Clone, Debug)]
pub struct SvgSnapshot {
    /// Names this file state; [`State::svg_bitmap`] takes it.
    pub key: String,
    /// The document's own size; `None` while it is read or when it failed.
    pub size: Option<(u32, u32)>,
    pub error: Option<Error>,
}

impl State {
    /// The state of the SVG file `path` (relative to the workspace), asking for it to be read
    /// when new. `None` when there is no such file.
    pub fn viewer_svg(&self, path: &str, foreground: [u8; 3]) -> Option<SvgSnapshot> {
        let full: PathBuf = self.cwd().join(path);
        let meta = std::fs::metadata(&full).ok()?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |elapsed| elapsed.as_nanos());
        let [r, g, b] = foreground;
        let key = format!("{path}:{}:{modified}:{r},{g},{b}", meta.len());
        let ui = &self.code.tools.ext.svg;
        if ui.load_wanted(&key) {
            self.code.tools.ext.want(Request::Svg {
                path: full,
                key: key.clone(),
                foreground,
            });
            return Some(SvgSnapshot {
                key,
                size: None,
                error: None,
            });
        }
        let (size, error) = match ui.document.as_ref()? {
            Ok(document) => (
                Some(document.size()),
                ui.raster
                    .as_ref()
                    .and_then(|(_, drawn)| drawn.as_ref().err().copied()),
            ),
            Err(error) => (None, Some(*error)),
        };
        Some(SvgSnapshot { key, size, error })
    }

    /// The drawing of the document `key` at `width` by `height` pixels. While that size is being
    /// drawn, the previous drawing stands in, to be stretched.
    pub fn svg_bitmap(&self, key: &str, width: u32, height: u32) -> Option<Arc<Bitmap>> {
        let ui = &self.code.tools.ext.svg;
        if !ui.has_raster(key, (width, height)) {
            self.code.tools.ext.want(Request::SvgRaster {
                key: key.to_owned(),
                width,
                height,
            });
        }
        let (_, drawn) = ui.raster.as_ref().filter(|_| ui.key == key)?;
        drawn.as_ref().ok().cloned()
    }
}
