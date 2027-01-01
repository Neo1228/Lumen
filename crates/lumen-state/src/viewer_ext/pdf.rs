//! PDF viewer: page navigation, zoom, fit modes and a thumbnail strip over pages that
//! `lumen_documents` draws on the viewer worker.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use lumen_documents::{Cancel, Error, MAX_PDF_BYTES, MAX_SIDE, PageSize, PdfDocument, PdfPage};

use super::{MAX_PICTURE_BYTES, Request};
use crate::State;

/// Zoom steps in percent.
const ZOOM_STEPS: [u16; 9] = [25, 50, 75, 100, 125, 150, 200, 300, 400];
/// Pinch spread that moves one rung of [`ZOOM_STEPS`].
const PDF_STEP: f32 = 1.25;
/// Longest side of a thumbnail in pixels: twice its box in the strip, and a little more.
const THUMB_SIDE: u32 = 200;
/// Pixels drawn for each logical pixel of the canvas.
const DENSITY: f32 = 2.0;
/// A canvas counts as this much larger at a time, so that dragging its edge draws rarely.
const CANVAS_STEP: u32 = 512;

/// What a page is drawn for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PdfSize {
    Thumb,
    Page(PageSize),
}

impl PdfSize {
    pub(crate) fn pixels(self) -> PageSize {
        match self {
            Self::Thumb => PageSize::longest(THUMB_SIDE),
            Self::Page(size) => size,
        }
    }
}

/// The slot of a drawing that answers no size: it is shown until there is another.
const STAND_IN: PdfSize = PdfSize::Page(PageSize::longest(1));

/// Width of the thumbnail strip beside the page (viewer layout).
pub(crate) const PDF_THUMB_STRIP_W: f32 = 92.0;

/// How the page is sized in the viewer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PdfZoom {
    #[default]
    FitWidth,
    FitPage,
    /// Percent of the page's natural (72 dpi) size.
    Percent(u16),
}

/// Size and modification time of a file.
pub(super) type Stamp = (u64, Option<SystemTime>);

#[derive(Default)]
pub(crate) struct PdfUi {
    /// The file on screen. Page and zoom belong to it, whatever is in it.
    path: String,
    stamp: Stamp,
    /// Path and stamp: names what the file held when it was read.
    key: String,
    /// The file changed and is being read again; until then the old pages stay on screen.
    stale: bool,
    info: Option<Result<PdfDocument, Error>>,
    page: usize,
    zoom: PdfZoom,
    thumbs: bool,
    pages: HashMap<Slot, Arc<PdfPage>>,
    order: Vec<Slot>,
    /// Pages that could not be drawn; they are not asked for again.
    failed: HashMap<Slot, Error>,
    /// First page shown at the top of the thumbnail strip (0-based).
    thumb_top: usize,
    /// Thumbnails the view reports fitting in the strip; wheel scrolling uses it.
    thumb_visible: Cell<usize>,
    /// The logical size of the page area, as the view painted it; 0 before.
    canvas: Cell<(f32, f32)>,
    /// After paging up from the top edge, land at the bottom of the previous page.
    bottom_pending: Cell<bool>,
    /// Size of the page on screen in percent of its natural size, as the view painted it.
    shown_percent: Cell<u16>,
    /// Pinch spread not yet worth a zoom step.
    spread: Option<f32>,
    /// Page and zoom left behind by documents shown earlier (oldest first), restored on return.
    remembered: Vec<(String, (usize, PdfZoom))>,
}

/// Documents whose page and zoom are remembered.
const REMEMBERED_DOCS: usize = 24;

/// A page and what it was drawn for.
type Slot = (usize, PdfSize);
/// One seeded page and its drawing.
type SeedPage = (Slot, Arc<PdfPage>);

impl PdfUi {
    /// Keep the shown document's page and zoom for when it comes back.
    fn remember_current(&mut self) {
        if self.path.is_empty() {
            return;
        }
        let key = self.path.clone();
        self.remembered.retain(|(known, _)| *known != key);
        self.remembered.push((key, (self.page, self.zoom)));
        if self.remembered.len() > REMEMBERED_DOCS {
            self.remembered.remove(0);
        }
    }

    /// Turn to the document `path`. `true` when another one was shown.
    pub(crate) fn sync(&mut self, path: Option<&str>) -> bool {
        match path {
            Some(path) if path == self.path => false,
            Some(path) => {
                self.remember_current();
                let remembered = std::mem::take(&mut self.remembered);
                let (page, zoom) = remembered
                    .iter()
                    .find(|(known, _)| known == path)
                    .map_or((1, self.zoom), |(_, saved)| *saved);
                *self = Self {
                    path: path.to_owned(),
                    key: path.to_owned(),
                    page: page.max(1),
                    thumbs: self.thumbs,
                    zoom,
                    remembered,
                    ..Self::default()
                };
                true
            }
            None if self.path.is_empty() => false,
            None => {
                self.remember_current();
                self.path.clear();
                self.key.clear();
                self.stamp = Stamp::default();
                self.stale = false;
                self.info = None;
                self.pages.clear();
                self.order.clear();
                self.failed.clear();
                true
            }
        }
    }

    /// The file is as `stamp` says. `true` when it was not before, so that it is read again.
    pub(super) fn restamp(&mut self, stamp: Stamp) -> bool {
        if self.stamp == stamp {
            return false;
        }
        let modified = stamp
            .1
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |elapsed| elapsed.as_nanos());
        self.key = format!("{}:{}:{modified}", self.path, stamp.0);
        self.stamp = stamp;
        self.stale = true;
        true
    }

    /// Of the pages before a change, the one on screen stands in until it is drawn again.
    fn keep_stand_in(&mut self) {
        let page = self.page;
        let shown = self
            .pages
            .iter()
            .filter(|((of, size), _)| *of == page && *size != PdfSize::Thumb)
            .max_by_key(|(_, drawn)| drawn.bitmap.rgba.len())
            .map(|(_, drawn)| Arc::clone(drawn));
        self.pages.clear();
        self.order.clear();
        self.failed.clear();
        if let Some(shown) = shown {
            self.pages.insert((page, STAND_IN), shown);
            self.order.push((page, STAND_IN));
        }
    }

    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    pub(super) fn path(&self) -> &str {
        &self.path
    }

    /// Scenes: a document with pages already drawn, or why it could not be opened.
    pub(crate) fn seed(
        &mut self,
        key: &str,
        info: Result<PdfDocument, Error>,
        page: usize,
        thumbs: bool,
        pages: Vec<SeedPage>,
    ) {
        self.path = key.to_owned();
        self.key = key.to_owned();
        self.info = Some(info);
        self.page = page;
        self.thumbs = thumbs;
        self.zoom = PdfZoom::FitWidth;
        self.order = pages.iter().map(|(slot, _)| *slot).collect();
        self.pages = pages.into_iter().collect();
        self.thumb_top = 0;
    }

    fn document(&self) -> Option<&PdfDocument> {
        self.info.as_ref()?.as_ref().ok()
    }

    /// The opened document for the worker, while it is still the one on screen.
    pub(super) fn document_of(&self, key: &str) -> Option<PdfDocument> {
        self.document()
            .filter(|_| self.key == key && !self.stale)
            .cloned()
    }

    pub(super) fn is_shown(&self, key: &str) -> bool {
        self.key == key
    }

    pub(super) fn shows_page(&self, page: usize) -> bool {
        self.page == page
    }

    fn last_page(&self) -> usize {
        self.document().map_or(1, |document| document.pages.max(1))
    }

    /// The first page in the thumbnail strip (0-based). At the end of a document the strip stays
    /// full, whatever page it was opened on.
    fn first_thumb(&self) -> usize {
        let visible = self.thumb_visible.get().max(1);
        self.thumb_top.min(self.last_page().saturating_sub(visible))
    }

    /// Whether the thumbnail of `page` (1-based) is on screen.
    pub(super) fn shows_thumb(&self, page: usize) -> bool {
        let first = self.first_thumb();
        self.thumbs && (first + 1..=first + self.thumb_visible.get().max(1)).contains(&page)
    }

    /// The drawing of `page` that answers `size`: made for it, or for another canvas and as
    /// large as this one would be.
    fn find(&self, page: usize, size: PdfSize) -> Option<&Arc<PdfPage>> {
        self.pages.get(&(page, size)).or_else(|| {
            let PdfSize::Page(asked) = size else {
                return None;
            };
            self.pages.iter().find_map(|((of, held), drawn)| {
                let same = *of == page
                    && *held != STAND_IN
                    && drawn.dpi == asked.dpi
                    && drawn.bitmap.width <= asked.width
                    && drawn.bitmap.height <= asked.height;
                same.then_some(drawn)
            })
        })
    }

    pub(super) fn forget_failures(&mut self, which: impl Fn(Error) -> bool) {
        self.failed.retain(|_, error| !which(*error));
        if matches!(&self.info, Some(Err(error)) if which(*error)) {
            self.info = None;
        }
    }

    pub(crate) fn has_info(&self, key: &str) -> bool {
        self.key == key && self.info.is_some() && !self.stale
    }

    pub(crate) fn has_page(&self, key: &str, page: usize, size: PdfSize) -> bool {
        self.key == key
            && (self.find(page, size).is_some() || self.failed.contains_key(&(page, size)))
    }

    pub(crate) fn set_info(&mut self, key: &str, info: Result<PdfDocument, Error>) {
        if self.key == key {
            // One that cannot be read may be half written: its page is kept for the next try.
            if let Ok(document) = &info {
                self.page = self.page.clamp(1, document.pages.max(1));
            }
            if std::mem::take(&mut self.stale) {
                self.keep_stand_in();
            }
            self.info = Some(info);
        }
    }

    /// `true` when there is a new drawing.
    pub(crate) fn set_page(
        &mut self,
        key: &str,
        page: usize,
        size: PdfSize,
        result: Result<PdfPage, Error>,
    ) -> bool {
        if self.key != key {
            return false;
        }
        let slot = (page, size);
        if size != PdfSize::Thumb && self.pages.remove(&(page, STAND_IN)).is_some() {
            self.order.retain(|held| *held != (page, STAND_IN));
        }
        let drawn = result.is_ok();
        match result {
            Ok(drawn) => {
                if self.pages.insert(slot, Arc::new(drawn)).is_none() {
                    self.order.push(slot);
                }
                self.trim();
            }
            Err(err) => {
                self.failed.insert(slot, err);
            }
        }
        drawn
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn fail_shown(&mut self, size: PdfSize, error: Error) {
        let page = self.page;
        self.pages
            .retain(|(of, held), _| *of != page || *held == PdfSize::Thumb);
        self.order
            .retain(|(of, held)| *of != page || *held == PdfSize::Thumb);
        self.failed.insert((page, size), error);
        // Of another size, as after a zoom.
        if let Some(thumb) = self.pages.get(&(page, PdfSize::Thumb)).cloned() {
            self.pages.insert((page, STAND_IN), thumb);
        }
    }

    /// Bytes of the drawings held.
    pub(crate) fn picture_bytes(&self) -> usize {
        self.pages.values().map(|page| page.bitmap.rgba.len()).sum()
    }

    /// Forget drawings beyond [`MAX_PICTURE_BYTES`], the oldest first: those off screen, then
    /// other sizes of what is on it. The newest stays, which alone is a third of that at most.
    fn trim(&mut self) {
        let mut bytes = self.picture_bytes();
        for on_screen in [false, true] {
            let mut at = 0;
            while bytes > MAX_PICTURE_BYTES && at + 1 < self.order.len() {
                let (page, size) = self.order[at];
                let shown = match size {
                    PdfSize::Thumb => self.shows_thumb(page),
                    PdfSize::Page(_) => self.shows_page(page),
                };
                if shown && !on_screen {
                    at += 1;
                    continue;
                }
                self.order.remove(at);
                if let Some(gone) = self.pages.remove(&(page, size)) {
                    bytes -= gone.bitmap.rgba.len();
                }
            }
        }
    }
}

pub(crate) fn open(path: &Path, cancel: &Cancel) -> Result<PdfDocument, Error> {
    let most = MAX_PDF_BYTES as u64 + 1;
    let size = std::fs::metadata(path).map_or(0, |meta| meta.len().min(most));
    // Of the right size from the start: growing would take twice as much for a moment.
    let mut data = Vec::with_capacity(size as usize + 1);
    std::fs::File::open(path)
        .and_then(|file| file.take(most).read_to_end(&mut data))
        .map_err(|_unreadable| Error::Broken)?;
    lumen_documents::load_pdf(data, cancel)
}

/// `None` when there is no such file.
pub(super) fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// What the PDF viewer shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfSnapshot {
    /// Page count; `None` while the document is being read.
    pub pages: Option<usize>,
    pub page: usize,
    pub zoom: PdfZoom,
    pub thumbs: bool,
    /// First page shown in the thumbnail strip (0-based).
    pub thumb_top: usize,
    pub title: Option<String>,
    pub version: Option<String>,
    pub encrypted: bool,
    /// Why the document could not be opened.
    pub error: Option<Error>,
    /// Why the shown page could not be drawn at the size asked for.
    pub page_error: Option<Error>,
}

impl State {
    /// The open PDF changed on disk: read it again, and stay on the page. One that is gone for a
    /// moment, as when a program builds it anew, stays as it was.
    pub(crate) fn sync_pdf_disk(&mut self) -> bool {
        let Some((_, full)) = self.viewer_pdf_key() else {
            return false;
        };
        let Some(stamp) = stamp_of(&full) else {
            return false;
        };
        if let Some(viewer) = self.preview.viewer.as_mut() {
            viewer.size = stamp.0;
        }
        self.code.tools.ext.pdf.restamp(stamp)
    }

    /// Path of the open PDF, as the viewer has it and absolute.
    pub(crate) fn viewer_pdf_key(&self) -> Option<(String, PathBuf)> {
        let viewer = self.preview.viewer.as_ref()?;
        if viewer.image_png.is_some() {
            return None;
        }
        viewer
            .path
            .to_ascii_lowercase()
            .ends_with(".pdf")
            .then(|| (viewer.path.clone(), self.ws.cwd.join(&viewer.path)))
    }

    /// Whether the open file is a PDF shown by the page viewer.
    pub fn viewer_pdf_active(&self) -> bool {
        self.viewer_pdf_key().is_some()
    }

    /// The viewer's page state.
    pub fn viewer_pdf(&self) -> Option<PdfSnapshot> {
        let (path, _) = self.viewer_pdf_key()?;
        let ui = &self.code.tools.ext.pdf;
        let ready = ui.path == path;
        let document = ui.document().filter(|_| ready);
        let page = if ready { ui.page.max(1) } else { 1 };
        Some(PdfSnapshot {
            pages: document.map(|document| document.pages.max(1)),
            page,
            zoom: ui.zoom,
            thumbs: ui.thumbs,
            thumb_top: if ready { ui.first_thumb() } else { 0 },
            title: document.and_then(|document| document.title.clone()),
            version: document.map(|document| document.version.to_owned()),
            encrypted: document.is_some_and(|document| document.encrypted),
            error: ui
                .info
                .as_ref()
                .filter(|_| ready)
                .and_then(|info| info.as_ref().err().copied()),
            page_error: ui
                .failed
                .get(&(page, self.pdf_size()))
                .copied()
                .filter(|_| ready),
        })
    }

    /// `page` at `size` when drawn; otherwise queues the drawing and returns `None`.
    pub fn pdf_page(&self, page: usize, size: PdfSize) -> Option<Arc<PdfPage>> {
        let (path, _) = self.viewer_pdf_key()?;
        let ui = &self.code.tools.ext.pdf;
        if ui.path == path
            && let Some(drawn) = ui.find(page, size)
        {
            self.code.tools.ext.note_taken();
            return Some(Arc::clone(drawn));
        }
        if ui.path == path
            && !ui.stale
            && ui.document().is_some()
            && !ui.failed.contains_key(&(page, size))
        {
            self.code.tools.ext.want(Request::PdfPage {
                key: ui.key.clone(),
                page,
                size,
            });
        }
        None
    }

    /// Any rendered size of `page` (the placeholder while the right size renders).
    pub fn pdf_page_any(&self, page: usize) -> Option<Arc<PdfPage>> {
        let ui = &self.code.tools.ext.pdf;
        ui.pages
            .iter()
            .filter(|((of, size), _)| *of == page && *size != PdfSize::Thumb)
            .max_by_key(|(_, drawn)| drawn.bitmap.rgba.len())
            .map(|(_, drawn)| Arc::clone(drawn))
    }

    /// Thumbnail of `page`; queues the render when it is missing.
    pub fn pdf_thumb(&self, page: usize) -> Option<Arc<PdfPage>> {
        self.pdf_page(page, PdfSize::Thumb)
    }

    /// What the page on screen is to be drawn at: twice the shown size for sharpness, and for a
    /// page that is fitted never more than the canvas shows.
    pub fn pdf_size(&self) -> PdfSize {
        let ui = &self.code.tools.ext.pdf;
        let (width, height) = ui.canvas.get();
        let side = |logical: f32| match (logical * DENSITY) as u32 {
            0 => MAX_SIDE,
            pixels => pixels.next_multiple_of(CANVAS_STEP).min(MAX_SIDE),
        };
        let (dpi, width, height) = match ui.zoom {
            PdfZoom::FitWidth => (144, side(width), MAX_SIDE),
            PdfZoom::FitPage => (144, side(width), side(height)),
            PdfZoom::Percent(percent) => {
                let wanted = u32::from(percent) * 72 / 100 * 2;
                let dpi = [48u32, 72, 96, 144, 192, 288, 400]
                    .into_iter()
                    .find(|dpi| *dpi >= wanted)
                    .unwrap_or(400);
                (dpi, MAX_SIDE, MAX_SIDE)
            }
        };
        PdfSize::Page(PageSize { dpi, width, height })
    }

    /// The first page in the thumbnail strip (0-based).
    pub fn pdf_first_thumb(&self) -> usize {
        self.code.tools.ext.pdf.first_thumb()
    }

    /// The view reports the logical size of the page area.
    pub fn pdf_note_canvas(&self, width: f32, height: f32) {
        self.code.tools.ext.pdf.canvas.set((width, height));
    }

    fn pdf_pages(&self) -> usize {
        self.code
            .tools
            .ext
            .pdf
            .info
            .as_ref()
            .and_then(|info| info.as_ref().ok())
            .map_or(1, |document| document.pages.max(1))
    }

    /// Show page `page` (1-based, clamped).
    pub fn pdf_goto(&mut self, page: usize) {
        let last = self.pdf_pages();
        let ui = &mut self.code.tools.ext.pdf;
        // One that is half written has no pages to go to, and its page is kept.
        if ui.document().is_none() {
            return;
        }
        let page = page.clamp(1, last);
        if ui.page != page {
            ui.page = page;
            self.preview.viewer_scroll = 0.0;
            let visible = ui.thumb_visible.get().max(1);
            ui.thumb_top = ui.first_thumb();
            if page - 1 < ui.thumb_top {
                ui.thumb_top = page - 1;
            } else if page > ui.thumb_top + visible {
                ui.thumb_top = page - visible;
            }
            ui.bottom_pending.set(false);
            self.mark_dirty();
        }
    }

    /// The view reports how many thumbnails fit in the strip.
    pub fn report_pdf_thumbs_visible(&self, per: usize) {
        self.code.tools.ext.pdf.thumb_visible.set(per.max(1));
    }

    /// Scroll the thumbnail strip by `delta` pixels (positive scrolls up). Returns whether it moved.
    pub fn pdf_scroll_thumbs(&mut self, delta: f32) -> bool {
        let last = self.pdf_pages();
        let ui = &mut self.code.tools.ext.pdf;
        let visible = ui.thumb_visible.get().max(1);
        let max_top = last.saturating_sub(visible);
        let step = 1;
        let next = if delta > 0.0 {
            ui.first_thumb().saturating_sub(step)
        } else {
            (ui.first_thumb() + step).min(max_top)
        };
        if next != ui.first_thumb() {
            ui.thumb_top = next;
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    /// Whether paging up at the top asked to land at the bottom of the current page.
    pub fn pdf_bottom_pending(&self) -> bool {
        self.code.tools.ext.pdf.bottom_pending.get()
    }

    /// Clear the "land at the bottom" request once the next wheel scroll consumes it.
    pub(crate) fn pdf_clear_bottom_pending(&self) {
        self.code.tools.ext.pdf.bottom_pending.set(false);
    }

    pub fn pdf_next(&mut self) {
        let page = self.code.tools.ext.pdf.page + 1;
        self.pdf_goto(page);
    }

    pub fn pdf_prev(&mut self) {
        let page = self.code.tools.ext.pdf.page.saturating_sub(1);
        self.pdf_goto(page);
    }

    /// Page to the previous page and land at its bottom (continuous-scroll boundary).
    pub(crate) fn pdf_prev_at_bottom(&mut self) -> bool {
        let before = self.code.tools.ext.pdf.page;
        self.pdf_prev();
        if self.code.tools.ext.pdf.page != before {
            self.code.tools.ext.pdf.bottom_pending.set(true);
            true
        } else {
            false
        }
    }

    /// Page to the next page (continuous-scroll boundary).
    pub(crate) fn pdf_next_from_bottom(&mut self) -> bool {
        let before = self.code.tools.ext.pdf.page;
        self.pdf_next();
        self.code.tools.ext.pdf.page != before
    }

    pub fn pdf_first(&mut self) {
        self.pdf_goto(1);
    }

    pub fn pdf_last(&mut self) {
        let last = self.pdf_pages();
        self.pdf_goto(last);
    }

    fn set_pdf_zoom(&mut self, zoom: PdfZoom) {
        if self.code.tools.ext.pdf.zoom != zoom {
            self.code.tools.ext.pdf.zoom = zoom;
            self.preview.viewer_scroll = 0.0;
            self.mark_dirty();
        }
    }

    pub fn pdf_zoom_fit_width(&mut self) {
        self.set_pdf_zoom(PdfZoom::FitWidth);
    }

    pub fn pdf_zoom_fit_page(&mut self) {
        self.set_pdf_zoom(PdfZoom::FitPage);
    }

    #[cfg(test)]
    pub fn pdf_zoom_actual(&mut self) {
        self.set_pdf_zoom(PdfZoom::Percent(100));
    }

    /// Percent a fit mode stands for is unknown here: stepping starts from 100%.
    fn pdf_current_percent(&self) -> u16 {
        match self.code.tools.ext.pdf.zoom {
            PdfZoom::Percent(percent) => percent,
            _ => 100,
        }
    }

    pub fn pdf_zoom_in(&mut self) {
        let current = self.pdf_current_percent();
        let next = ZOOM_STEPS
            .into_iter()
            .find(|step| *step > current)
            .unwrap_or(400);
        self.set_pdf_zoom(PdfZoom::Percent(next));
    }

    pub fn pdf_zoom_out(&mut self) {
        let current = self.pdf_current_percent();
        let next = ZOOM_STEPS
            .into_iter()
            .rev()
            .find(|step| *step < current)
            .unwrap_or(25);
        self.set_pdf_zoom(PdfZoom::Percent(next));
    }

    /// The view reports how large it painted the page; a pinch steps from there.
    pub fn pdf_note_percent(&self, percent: f32) {
        self.code
            .tools
            .ext
            .pdf
            .shown_percent
            .set(percent.round() as u16);
    }

    /// Spread a pinch at height `y` over the page box that starts at `top`. A full step moves
    /// one rung up or down the ladder of the zoom keys and keeps that height of the page put.
    pub(crate) fn pdf_pinch(&mut self, y: f32, factor: f32, top: f32) {
        let spread = self.code.tools.ext.pdf.spread.unwrap_or(1.0) * factor;
        let larger = spread >= PDF_STEP;
        if !larger && spread > PDF_STEP.recip() {
            self.code.tools.ext.pdf.spread = Some(spread);
            return;
        }
        self.code.tools.ext.pdf.spread = None;
        let shown = match self.code.tools.ext.pdf.zoom {
            PdfZoom::Percent(percent) => percent,
            _ => self.code.tools.ext.pdf.shown_percent.get().max(1),
        };
        let mut rungs = ZOOM_STEPS.into_iter();
        let next = if larger {
            rungs.find(|step| *step > shown)
        } else {
            rungs.rev().find(|step| *step < shown)
        };
        let Some(next) = next else {
            return;
        };
        let scroll = self.preview.viewer_scroll;
        self.set_pdf_zoom(PdfZoom::Percent(next));
        let grow = f32::from(next) / f32::from(shown) - 1.0;
        self.preview.viewer_scroll = (scroll + (y - top) * grow).max(0.0);
    }

    pub fn pdf_toggle_thumbs(&mut self) {
        self.code.tools.ext.pdf.thumbs = !self.code.tools.ext.pdf.thumbs;
        self.mark_dirty();
    }

    /// Open the PDF in the OS default viewer.
    pub fn pdf_open_external(&mut self) -> bool {
        let Some((path, _)) = self.viewer_pdf_key() else {
            return false;
        };
        self.open_in_default_app(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_and_zoom_return_with_their_document() {
        let mut ui = PdfUi::default();
        ui.sync(Some("a.pdf"));
        ui.page = 7;
        ui.zoom = PdfZoom::Percent(150);
        ui.sync(Some("b.pdf"));
        assert_eq!(ui.page, 1, "a new document opens on page one");
        ui.sync(None);
        ui.sync(Some("a.pdf"));
        assert_eq!((ui.page, ui.zoom), (7, PdfZoom::Percent(150)));
        ui.sync(Some("b.pdf"));
        assert_eq!(ui.page, 1);
    }

    /// Bytes decide what is kept, not how many pages there are.
    #[test]
    fn drawings_off_screen_go_before_the_limit_is_passed() {
        let mut ui = PdfUi::default();
        ui.sync(Some("a.pdf"));
        ui.page = 2;
        let full = PdfSize::Page(PageSize {
            dpi: 400,
            width: MAX_SIDE,
            height: MAX_SIDE,
        });
        let drawing = |side: u32| PdfPage {
            bitmap: Arc::new(lumen_documents::Bitmap {
                width: side,
                height: side,
                rgba: vec![0; (side * side * 4) as usize],
            }),
            dpi: 400,
        };
        // 64 MB each: three fit.
        for page in [2, 1, 3, 4, 5, 6] {
            ui.set_page("a.pdf", page, full, Ok(drawing(4000)));
            assert!(ui.picture_bytes() <= MAX_PICTURE_BYTES);
            assert!(ui.has_page("a.pdf", page, full), "the newest stays");
            assert!(ui.has_page("a.pdf", 2, full), "what is on screen stays");
        }
        assert!(!ui.has_page("a.pdf", 1, full));
    }
}
