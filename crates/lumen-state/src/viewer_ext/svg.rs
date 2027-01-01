//! The SVG file on screen: parsed and drawn by `lumen_documents` on the viewer worker.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_documents::{Bitmap, Cancel, Error, SvgDocument};

use super::Request;
use crate::State;

/// Longest side of the first drawing, made with the parse so a picture shows at once; the view
/// then asks for the exact size.
const FIRST_SIDE: u32 = 1024;
/// A parsed document and its first drawing.
pub(crate) type Loaded = (SvgDocument, Bitmap);
/// Largest SVG file read for the picture.
const MAX_BYTES: u64 = lumen_documents::MAX_SVG_BYTES as u64;

/// A drawing and the pixel size it was asked for.
type Drawn = ((u32, u32), Arc<Bitmap>);

#[derive(Default)]
pub(crate) struct SvgUi {
    /// Path, file stamp and foreground colour of what is held.
    key: String,
    document: Option<Result<SvgDocument, Error>>,
    /// The last drawing that went well. Another size that fails does not replace it.
    raster: Option<Drawn>,
    failed: Option<((u32, u32), Error)>,
    /// The document and the size the view asked for last.
    asked: RefCell<Asked>,
    asked_size: Cell<(u32, u32)>,
}

#[derive(Default)]
struct Asked {
    key: String,
    path: PathBuf,
}

impl SvgUi {
    pub(super) fn is_asked(&self, key: &str) -> bool {
        self.asked.borrow().key == key
    }

    pub(super) fn is_asked_size(&self, size: (u32, u32)) -> bool {
        self.asked_size.get() == size
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn fail_asked(&mut self, error: Error) {
        self.failed = Some((self.asked_size.get(), error));
    }

    /// The file the view asked for last.
    pub(crate) fn path(&self) -> PathBuf {
        self.asked.borrow().path.clone()
    }

    pub(super) fn forget_failures(&mut self, which: impl Fn(Error) -> bool) {
        if matches!(&self.document, Some(Err(error)) if which(*error)) {
            self.document = None;
        }
        self.failed.take_if(|(_, error)| which(*error));
    }

    fn load_wanted(&self, key: &str) -> bool {
        self.key != key || self.document.is_none()
    }

    pub(crate) fn has_document(&self, key: &str) -> bool {
        !self.load_wanted(key)
    }

    pub(super) fn has_raster(&self, key: &str, size: (u32, u32)) -> bool {
        let drawn = self.raster.as_ref().map(|(size, _)| *size);
        let failed = self.failed.map(|(size, _)| size);
        self.key == key && [drawn, failed].contains(&Some(size))
    }

    pub(super) fn document(&self, key: &str) -> Option<SvgDocument> {
        let document = self.document.as_ref().filter(|_| self.key == key)?;
        document.as_ref().ok().cloned()
    }

    /// `true` when there is a new drawing. What nobody asks for any more is not kept.
    pub(super) fn set_document(&mut self, key: String, loaded: Result<Loaded, Error>) -> bool {
        if !self.is_asked(&key) {
            return false;
        }
        let (document, raster) = match loaded {
            Ok((document, drawn)) => {
                let size = (drawn.width, drawn.height);
                (Ok(document), Some((size, Arc::new(drawn))))
            }
            Err(error) => (Err(error), None),
        };
        self.key = key;
        self.document = Some(document);
        self.raster = raster;
        self.failed = None;
        self.raster.is_some()
    }

    pub(super) fn set_raster(
        &mut self,
        key: &str,
        size: (u32, u32),
        raster: Result<Bitmap, Error>,
    ) -> bool {
        if self.key != key {
            return false;
        }
        match raster {
            Ok(drawn) => {
                self.raster = Some((size, Arc::new(drawn)));
                self.failed = None;
                true
            }
            Err(error) => {
                self.failed = Some((size, error));
                false
            }
        }
    }
}

pub(super) fn load(path: &Path, foreground: [u8; 3], cancel: &Cancel) -> Result<Loaded, Error> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut data))
        .map_err(|_unreadable| Error::Broken)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    lumen_documents::load_svg(data, foreground, FIRST_SIDE, cancel)
}

/// What the viewer knows about the SVG file on screen.
#[derive(Clone, Debug)]
pub struct SvgSnapshot {
    /// Names this file state; [`State::svg_bitmap`] takes it.
    pub key: String,
    /// The document's own size; `None` while it is read or when it failed.
    pub size: Option<(u32, u32)>,
    /// Why there is no picture, or none of the size asked for last.
    pub error: Option<Error>,
}

impl State {
    /// Keep nothing of a drawing that is no longer in the viewer.
    pub(super) fn drop_svg_off_screen(&mut self) {
        let shown = self
            .preview
            .viewer
            .as_ref()
            .map(|v| self.ws.cwd.join(&v.path));
        let svg = &mut self.code.tools.ext.svg;
        let asked = svg.path();
        if !asked.as_os_str().is_empty() && shown.is_none_or(|shown| shown != asked) {
            *svg = SvgUi::default();
        }
    }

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
        *ui.asked.borrow_mut() = Asked {
            key: key.clone(),
            path: full.clone(),
        };
        if ui.load_wanted(&key) && !self.document_is_held(path) {
            self.code.tools.ext.want(Request::Svg {
                path: full,
                key: key.clone(),
                foreground,
            });
        }
        if ui.load_wanted(&key) {
            return Some(SvgSnapshot {
                key,
                size: None,
                error: None,
            });
        }
        let (size, error) = match ui.document.as_ref()? {
            Ok(document) => {
                let asked = ui.asked_size.get();
                let failed = ui.failed.filter(|(size, _)| *size == asked);
                (Some(document.size()), failed.map(|(_, error)| error))
            }
            Err(error) => (None, Some(*error)),
        };
        Some(SvgSnapshot { key, size, error })
    }

    /// The drawing of the document `key` at `width` by `height` pixels. While that size is being
    /// drawn, the previous drawing stands in, to be stretched.
    pub fn svg_bitmap(&self, key: &str, width: u32, height: u32) -> Option<Arc<Bitmap>> {
        let ui = &self.code.tools.ext.svg;
        ui.asked_size.set((width, height));
        if !ui.has_raster(key, (width, height)) {
            self.code.tools.ext.want(Request::SvgRaster {
                key: key.to_owned(),
                width,
                height,
            });
        }
        let (_, drawn) = ui.raster.as_ref().filter(|_| ui.key == key)?;
        self.code.tools.ext.note_taken();
        Some(Arc::clone(drawn))
    }
}
