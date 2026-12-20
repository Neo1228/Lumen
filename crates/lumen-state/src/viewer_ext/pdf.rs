//! PDF viewer: page navigation, zoom, fit modes and a thumbnail strip over pages rasterised by
//! an installed renderer (`pdftoppm`, `mutool` or Quick Look).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_editor::pdf::{PdfInfo, PdfTool, find_tool, pdf_info, render_page};

use super::Request;
use crate::State;

/// Zoom steps in percent.
const ZOOM_STEPS: [u16; 9] = [25, 50, 75, 100, 125, 150, 200, 300, 400];
/// Rendered full-size pages kept.
const MAX_PAGES: usize = 12;
/// Rendered thumbnails kept.
const MAX_THUMBS: usize = 120;
/// DPI of a thumbnail (the renderer's lower bound).
pub(crate) const THUMB_DPI: u32 = 24;
/// Largest PDF read for its metadata.
const MAX_INFO_BYTES: u64 = 64 * 1024 * 1024;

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
    info: Option<PdfInfo>,
    page: usize,
    zoom: PdfZoom,
    thumbs: bool,
    pages: HashMap<(usize, u32), Arc<Vec<u8>>>,
    order: Vec<(usize, u32)>,
    tool: Option<PdfTool>,
    error: Option<String>,
}

/// One seeded page: `(page, width)` and its PNG bytes.
type SeedPage = ((usize, u32), Arc<Vec<u8>>);

impl PdfUi {
    pub(crate) fn sync(&mut self, key: Option<&str>) -> bool {
        match key {
            Some(key) if key == self.key => false,
            Some(key) => {
                *self = Self {
                    key: key.to_owned(),
                    page: 1,
                    thumbs: self.thumbs,
                    zoom: self.zoom,
                    ..Self::default()
                };
                true
            }
            None if self.key.is_empty() => false,
            None => {
                self.key.clear();
                self.info = None;
                self.pages.clear();
                self.order.clear();
                true
            }
        }
    }

    /// Scenes: a document with pages already rendered (no renderer needed).
    pub(crate) fn seed(
        &mut self,
        key: &str,
        info: PdfInfo,
        page: usize,
        thumbs: bool,
        pages: Vec<SeedPage>,
    ) {
        self.key = key.to_owned();
        self.info = Some(info);
        self.page = page;
        self.thumbs = thumbs;
        self.zoom = PdfZoom::FitWidth;
        self.tool = (!pages.is_empty()).then_some(PdfTool::Pdftoppm);
        self.order = pages.iter().map(|(slot, _)| *slot).collect();
        self.pages = pages.into_iter().collect();
    }

    pub(crate) fn has_info(&self, key: &str) -> bool {
        self.key == key && self.info.is_some()
    }

    pub(crate) fn has_page(&self, key: &str, page: usize, dpi: u32) -> bool {
        self.key == key && self.pages.contains_key(&(page, dpi))
    }

    pub(crate) fn set_info(&mut self, key: &str, info: PdfInfo) {
        if self.key == key {
            self.page = self.page.clamp(1, info.pages.max(1));
            self.info = Some(info);
        }
    }

    pub(crate) fn set_page(
        &mut self,
        key: &str,
        page: usize,
        dpi: u32,
        result: Result<(Arc<Vec<u8>>, PdfTool), String>,
    ) {
        if self.key != key {
            return;
        }
        match result {
            Ok((png, tool)) => {
                self.tool = Some(tool);
                self.error = None;
                let slot = (page, dpi);
                if self.pages.insert(slot, png).is_none() {
                    self.order.push(slot);
                }
                self.trim();
            }
            Err(err) => self.error = Some(err),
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

pub(crate) fn read_info(path: &Path) -> PdfInfo {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_INFO_BYTES).read_to_end(&mut bytes));
    if read.is_err() {
        return PdfInfo::default();
    }
    pdf_info(&bytes)
}

pub(crate) fn render(
    path: &Path,
    page: usize,
    dpi: u32,
    out_dir: &Path,
    dirs: &[PathBuf],
) -> Result<(Arc<Vec<u8>>, PdfTool), String> {
    std::fs::create_dir_all(out_dir).map_err(|err| format!("pdf work dir: {err}"))?;
    render_page(path, page, dpi, out_dir, dirs).map(|(png, tool)| (Arc::new(png), tool))
}

/// What the PDF viewer shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfSnapshot {
    /// Page count; `None` while the document is being read.
    pub pages: Option<usize>,
    pub page: usize,
    pub zoom: PdfZoom,
    pub thumbs: bool,
    pub title: Option<String>,
    pub version: Option<String>,
    pub encrypted: bool,
    /// Name of the renderer in use (`None` until a page rendered or when none is installed).
    pub renderer: Option<&'static str>,
    /// A renderer is installed (otherwise the viewer shows the metadata card only).
    pub renderer_available: bool,
    pub error: Option<String>,
}

impl State {
    /// Key and absolute path of the open PDF.
    pub(crate) fn viewer_pdf_key(&self) -> Option<(String, PathBuf)> {
        let viewer = self.viewer.as_ref()?;
        if viewer.image_png.is_some() {
            return None;
        }
        viewer
            .path
            .to_ascii_lowercase()
            .ends_with(".pdf")
            .then(|| (viewer.path.clone(), self.cwd.join(&viewer.path)))
    }

    /// Whether the open file is a PDF shown by the page viewer.
    pub fn viewer_pdf_active(&self) -> bool {
        self.viewer_pdf_key().is_some()
    }

    /// The viewer's page state.
    pub fn viewer_pdf(&self) -> Option<PdfSnapshot> {
        let (key, _) = self.viewer_pdf_key()?;
        let ui = &self.tools.ext.pdf;
        let ready = ui.key == key;
        let available = ui.tool.is_some() || find_tool(&self.tools.ext.tool_dirs()).is_some();
        Some(PdfSnapshot {
            pages: ready
                .then(|| ui.info.as_ref().map(|info| info.pages.max(1)))
                .flatten(),
            page: if ready { ui.page.max(1) } else { 1 },
            zoom: ui.zoom,
            thumbs: ui.thumbs,
            title: ui
                .info
                .as_ref()
                .and_then(|info| info.title.clone())
                .filter(|_| ready),
            version: ui
                .info
                .as_ref()
                .and_then(|info| info.version.clone())
                .filter(|_| ready),
            encrypted: ready && ui.info.as_ref().is_some_and(|info| info.encrypted),
            renderer: ui.tool.map(PdfTool::program).filter(|_| ready),
            renderer_available: available,
            error: ui.error.clone().filter(|_| ready),
        })
    }

    /// PNG of `page` at `dpi` when rendered; otherwise queues the render and returns `None`.
    pub fn pdf_page_png(&self, page: usize, dpi: u32) -> Option<Arc<Vec<u8>>> {
        let (key, path) = self.viewer_pdf_key()?;
        let ui = &self.tools.ext.pdf;
        if ui.key == key
            && let Some(png) = ui.pages.get(&(page, dpi))
        {
            return Some(Arc::clone(png));
        }
        if ui.error.is_none() && ui.info.is_some() {
            self.tools.ext.want(Request::PdfPage {
                path,
                key,
                page,
                dpi,
            });
        }
        None
    }

    /// Any rendered size of `page` with its dpi (the placeholder while the right size renders).
    pub fn pdf_page_any(&self, page: usize) -> Option<(Arc<Vec<u8>>, u32)> {
        let ui = &self.tools.ext.pdf;
        ui.pages
            .iter()
            .filter(|((p, dpi), _)| *p == page && *dpi != THUMB_DPI)
            .max_by_key(|((_, dpi), _)| *dpi)
            .map(|((_, dpi), png)| (Arc::clone(png), *dpi))
    }

    /// Thumbnail PNG of `page`; queues the render when it is missing.
    pub fn pdf_thumb_png(&self, page: usize) -> Option<Arc<Vec<u8>>> {
        self.pdf_page_png(page, THUMB_DPI)
    }

    /// Dots per inch to render at for the current zoom (2x of the shown size for sharpness).
    pub fn pdf_dpi(&self) -> u32 {
        match self.tools.ext.pdf.zoom {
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
        self.tools
            .ext
            .pdf
            .info
            .as_ref()
            .map_or(1, |info| info.pages.max(1))
    }

    /// Show page `page` (1-based, clamped).
    pub fn pdf_goto(&mut self, page: usize) {
        let last = self.pdf_pages();
        let ui = &mut self.tools.ext.pdf;
        let page = page.clamp(1, last);
        if ui.page != page {
            ui.page = page;
            self.viewer_scroll = 0.0;
            self.mark_dirty();
        }
    }

    pub fn pdf_next(&mut self) {
        let page = self.tools.ext.pdf.page + 1;
        self.pdf_goto(page);
    }

    pub fn pdf_prev(&mut self) {
        let page = self.tools.ext.pdf.page.saturating_sub(1);
        self.pdf_goto(page);
    }

    pub fn pdf_first(&mut self) {
        self.pdf_goto(1);
    }

    pub fn pdf_last(&mut self) {
        let last = self.pdf_pages();
        self.pdf_goto(last);
    }

    fn set_pdf_zoom(&mut self, zoom: PdfZoom) {
        if self.tools.ext.pdf.zoom != zoom {
            self.tools.ext.pdf.zoom = zoom;
            self.viewer_scroll = 0.0;
            self.mark_dirty();
        }
    }

    pub fn pdf_zoom_fit_width(&mut self) {
        self.set_pdf_zoom(PdfZoom::FitWidth);
    }

    pub fn pdf_zoom_fit_page(&mut self) {
        self.set_pdf_zoom(PdfZoom::FitPage);
    }

    pub fn pdf_zoom_actual(&mut self) {
        self.set_pdf_zoom(PdfZoom::Percent(100));
    }

    /// Percent a fit mode stands for is unknown here: stepping starts from 100%.
    fn pdf_current_percent(&self) -> u16 {
        match self.tools.ext.pdf.zoom {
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

    pub fn pdf_toggle_thumbs(&mut self) {
        self.tools.ext.pdf.thumbs = !self.tools.ext.pdf.thumbs;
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
