//! PDF viewer: page navigation, zoom, fit modes and a thumbnail strip over pages that
//! `lumen_documents` draws on the viewer worker.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_documents::{Cancel, Error, MAX_PDF_BYTES, PdfDocument, PdfPage};

use super::Request;
use crate::State;

/// Zoom steps in percent.
const ZOOM_STEPS: [u16; 9] = [25, 50, 75, 100, 125, 150, 200, 300, 400];
/// Pinch spread that moves one rung of [`ZOOM_STEPS`].
const PDF_STEP: f32 = 1.25;
/// Rendered full-size pages kept.
const MAX_PAGES: usize = 12;
/// Rendered thumbnails kept.
const MAX_THUMBS: usize = 120;
/// DPI of a thumbnail.
pub(crate) const THUMB_DPI: u32 = 24;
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

#[derive(Default)]
pub(crate) struct PdfUi {
    key: String,
    info: Option<Result<PdfDocument, Error>>,
    page: usize,
    zoom: PdfZoom,
    thumbs: bool,
    pages: HashMap<(usize, u32), Arc<PdfPage>>,
    order: Vec<(usize, u32)>,
    /// Pages that could not be drawn; they are not asked for again.
    failed: HashMap<(usize, u32), Error>,
    /// First page shown at the top of the thumbnail strip (0-based).
    thumb_top: usize,
    /// Thumbnails the view reports fitting in the strip; wheel scrolling uses it.
    thumb_visible: Cell<usize>,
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

/// One seeded page: `(page, dpi)` and its drawing.
type SeedPage = ((usize, u32), Arc<PdfPage>);

impl PdfUi {
    /// Keep the shown document's page and zoom for when it comes back.
    fn remember_current(&mut self) {
        if self.key.is_empty() {
            return;
        }
        let key = self.key.clone();
        self.remembered.retain(|(known, _)| *known != key);
        self.remembered.push((key, (self.page, self.zoom)));
        if self.remembered.len() > REMEMBERED_DOCS {
            self.remembered.remove(0);
        }
    }

    pub(crate) fn sync(&mut self, key: Option<&str>) -> bool {
        match key {
            Some(key) if key == self.key => false,
            Some(key) => {
                self.remember_current();
                let remembered = std::mem::take(&mut self.remembered);
                let (page, zoom) = remembered
                    .iter()
                    .find(|(known, _)| known == key)
                    .map_or((1, self.zoom), |(_, saved)| *saved);
                *self = Self {
                    key: key.to_owned(),
                    page: page.max(1),
                    thumbs: self.thumbs,
                    zoom,
                    remembered,
                    ..Self::default()
                };
                true
            }
            None if self.key.is_empty() => false,
            None => {
                self.remember_current();
                self.key.clear();
                self.info = None;
                self.pages.clear();
                self.order.clear();
                self.failed.clear();
                true
            }
        }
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
        self.document().filter(|_| self.key == key).cloned()
    }

    pub(super) fn is_shown(&self, key: &str) -> bool {
        self.key == key
    }

    pub(super) fn shows_page(&self, page: usize) -> bool {
        self.page == page
    }

    /// Whether the thumbnail of `page` is on screen, or next to one that is.
    pub(super) fn shows_thumb(&self, page: usize) -> bool {
        let first = self.thumb_top.saturating_sub(1);
        (first..=self.thumb_top + self.thumb_visible.get() + 1).contains(&page)
    }

    pub(super) fn forget_passing_failures(&mut self) {
        self.failed.retain(|_, error| !error.is_passing());
        if matches!(&self.info, Some(Err(error)) if error.is_passing()) {
            self.info = None;
        }
    }

    pub(crate) fn has_info(&self, key: &str) -> bool {
        self.key == key && self.info.is_some()
    }

    pub(crate) fn has_page(&self, key: &str, page: usize, dpi: u32) -> bool {
        self.key == key
            && (self.pages.contains_key(&(page, dpi)) || self.failed.contains_key(&(page, dpi)))
    }

    pub(crate) fn set_info(&mut self, key: &str, info: Result<PdfDocument, Error>) {
        if self.key == key {
            let pages = info.as_ref().map_or(1, |document| document.pages);
            self.page = self.page.clamp(1, pages.max(1));
            self.info = Some(info);
        }
    }

    pub(crate) fn set_page(
        &mut self,
        key: &str,
        page: usize,
        dpi: u32,
        result: Result<PdfPage, Error>,
    ) {
        if self.key != key {
            return;
        }
        let slot = (page, dpi);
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
    }

    /// Forget the oldest pages beyond the bounds (thumbnails and full pages counted apart).
    fn trim(&mut self) {
        let thumbs = self
            .order
            .iter()
            .filter(|(_, dpi)| *dpi == THUMB_DPI)
            .count();
        let fulls = self.order.len() - thumbs;
        let (mut over_thumbs, mut over_fulls) = (
            thumbs.saturating_sub(MAX_THUMBS),
            fulls.saturating_sub(MAX_PAGES),
        );
        let mut keep = Vec::with_capacity(self.order.len());
        for slot in std::mem::take(&mut self.order) {
            let over = if slot.1 == THUMB_DPI {
                &mut over_thumbs
            } else {
                &mut over_fulls
            };
            if *over > 0 {
                *over -= 1;
                self.pages.remove(&slot);
            } else {
                keep.push(slot);
            }
        }
        self.order = keep;
    }
}

pub(crate) fn open(path: &Path, cancel: &Cancel) -> Result<PdfDocument, Error> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_PDF_BYTES as u64 + 1).read_to_end(&mut data))
        .map_err(|_unreadable| Error::Broken)?;
    lumen_documents::load_pdf(data, cancel)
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
    /// Key and absolute path of the open PDF.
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
        let (key, _) = self.viewer_pdf_key()?;
        let ui = &self.code.tools.ext.pdf;
        let ready = ui.key == key;
        let document = ui.document().filter(|_| ready);
        let page = if ready { ui.page.max(1) } else { 1 };
        Some(PdfSnapshot {
            pages: document.map(|document| document.pages.max(1)),
            page,
            zoom: ui.zoom,
            thumbs: ui.thumbs,
            thumb_top: if ready { ui.thumb_top } else { 0 },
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
                .get(&(page, self.pdf_dpi()))
                .copied()
                .filter(|_| ready),
        })
    }

    /// `page` at `dpi` when drawn; otherwise queues the drawing and returns `None`.
    pub fn pdf_page(&self, page: usize, dpi: u32) -> Option<Arc<PdfPage>> {
        let (key, _) = self.viewer_pdf_key()?;
        let ui = &self.code.tools.ext.pdf;
        if ui.key == key
            && let Some(drawn) = ui.pages.get(&(page, dpi))
        {
            self.code.tools.ext.note_taken();
            return Some(Arc::clone(drawn));
        }
        if ui.document().is_some() && !ui.failed.contains_key(&(page, dpi)) {
            self.code
                .tools
                .ext
                .want(Request::PdfPage { key, page, dpi });
        }
        None
    }

    /// Any rendered size of `page` with its dpi (the placeholder while the right size renders).
    pub fn pdf_page_any(&self, page: usize) -> Option<Arc<PdfPage>> {
        let ui = &self.code.tools.ext.pdf;
        ui.pages
            .iter()
            .filter(|((p, dpi), _)| *p == page && *dpi != THUMB_DPI)
            .max_by_key(|((_, dpi), _)| *dpi)
            .map(|(_, drawn)| Arc::clone(drawn))
    }

    /// Thumbnail of `page`; queues the render when it is missing.
    pub fn pdf_thumb(&self, page: usize) -> Option<Arc<PdfPage>> {
        self.pdf_page(page, THUMB_DPI)
    }

    /// Dots per inch to render at for the current zoom (2x of the shown size for sharpness).
    pub fn pdf_dpi(&self) -> u32 {
        match self.code.tools.ext.pdf.zoom {
            PdfZoom::FitWidth | PdfZoom::FitPage => 144,
            PdfZoom::Percent(percent) => {
                let wanted = u32::from(percent) * 72 / 100 * 2;
                [48u32, 72, 96, 144, 192, 288, 400]
                    .into_iter()
                    .find(|dpi| *dpi >= wanted)
                    .unwrap_or(400)
            }
        }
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
        let page = page.clamp(1, last);
        if ui.page != page {
            ui.page = page;
            self.preview.viewer_scroll = 0.0;
            let visible = ui.thumb_visible.get().max(1);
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
            ui.thumb_top.saturating_sub(step)
        } else {
            (ui.thumb_top + step).min(max_top)
        };
        if next != ui.thumb_top {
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
}
