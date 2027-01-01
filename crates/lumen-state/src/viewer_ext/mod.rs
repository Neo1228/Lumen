//! State behind the PDF, media and Mermaid viewer surfaces: page navigation and zoom, the
//! metadata card with a play button, and rendered diagram blocks. Slow work (reading a document,
//! rasterising a page, running `mmdc`) runs on one worker at a time; the views only read what
//! has arrived and ask for what is missing through interior-mutable request lists.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;

use lumen_core::jobs::{Job, JobPoll};
use lumen_editor::media_info::PlayerCommand;

use crate::State;

mod kernel;
mod keys;
mod media;
mod mermaid;
mod notebook;
mod pdf;
mod svg;

pub use media::MediaSnapshot;
pub use mermaid::MermaidBlockView;
pub use notebook::notebook_image_bytes;
pub(crate) use pdf::PDF_THUMB_STRIP_W;
pub(crate) use pdf::THUMB_DPI;
pub use pdf::{PdfSnapshot, PdfZoom};
pub use svg::SvgSnapshot;

/// One unit of background work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    PdfInfo {
        path: PathBuf,
        key: String,
    },
    PdfPage {
        path: PathBuf,
        key: String,
        page: usize,
        dpi: u32,
    },
    Media {
        path: PathBuf,
        key: String,
    },
    Mermaid {
        source: String,
    },
    Svg {
        path: PathBuf,
        key: String,
        foreground: [u8; 3],
    },
    SvgRaster {
        key: String,
        width: u32,
        height: u32,
    },
}

/// What a finished request produced.
pub(crate) enum Outcome {
    PdfInfo {
        key: String,
        info: lumen_editor::pdf::PdfInfo,
    },
    PdfPage {
        key: String,
        page: usize,
        dpi: u32,
        result: Result<(std::sync::Arc<[u8]>, lumen_editor::pdf::PdfTool), String>,
    },
    Media {
        key: String,
        info: Option<lumen_editor::media_info::MediaInfo>,
    },
    Mermaid {
        source: String,
        result: Result<Option<Vec<u8>>, String>,
    },
    Svg {
        key: String,
        document: Result<lumen_documents::SvgDocument, lumen_documents::Error>,
    },
    SvgRaster {
        key: String,
        size: (u32, u32),
        raster: Result<lumen_documents::Bitmap, lumen_documents::Error>,
    },
}

/// A request running on the worker.
pub(crate) struct ExtJob {
    pub(crate) job: Job<Outcome>,
}

/// Launches the OS default application; replaced in tests.
pub(crate) type Launcher = fn(&PlayerCommand) -> Result<(), String>;

pub(crate) struct ViewerExt {
    pub(crate) pdf: pdf::PdfUi,
    pub(crate) media: media::MediaUi,
    pub(crate) mermaid: mermaid::MermaidUi,
    pub(crate) svg: svg::SvgUi,
    pub(crate) kernel: kernel::KernelUi,
    /// Requests views made while drawing, served one at a time.
    pub(crate) queue: RefCell<VecDeque<Request>>,
    pub(crate) job: Option<ExtJob>,
    /// Directories searched for `pdftoppm`, `mutool` and `mmdc`; `None` means PATH plus the
    /// usual package-manager prefixes.
    pub(crate) search_dirs: Option<Vec<PathBuf>>,
    pub(crate) launcher: Launcher,
}

fn launch_default(command: &PlayerCommand) -> Result<(), String> {
    let mut child = lumen_common::proc::command(&command.program)
        .args(&command.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())?;
    // Reap the launcher so it never lingers as a zombie; the player itself is detached.
    std::thread::spawn(lumen_i18n::inherit(move || {
        let _ = child.wait();
    }));
    Ok(())
}

impl Default for ViewerExt {
    fn default() -> Self {
        Self {
            pdf: pdf::PdfUi::default(),
            media: media::MediaUi::default(),
            mermaid: mermaid::MermaidUi::default(),
            svg: svg::SvgUi::default(),
            kernel: kernel::KernelUi::default(),
            queue: RefCell::new(VecDeque::new()),
            job: None,
            search_dirs: None,
            launcher: launch_default,
        }
    }
}

impl ViewerExt {
    pub(crate) fn tool_dirs(&self) -> Vec<PathBuf> {
        if let Some(dirs) = &self.search_dirs {
            return dirs.clone();
        }
        let mut dirs: Vec<PathBuf> = lumen_common::proc::login_env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default();
        for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            let extra = PathBuf::from(extra);
            if !dirs.contains(&extra) {
                dirs.push(extra);
            }
        }
        dirs
    }

    /// Queue `request` once: skipped while it is already queued or running.
    pub(crate) fn want(&self, request: Request) {
        let mut queue = self.queue.borrow_mut();
        if !queue.contains(&request) {
            queue.push_back(request);
        }
    }
}

impl State {
    /// Directory for rendered pages and diagrams (inside the data directory).
    pub(crate) fn viewer_cache_dir(&self, name: &str) -> PathBuf {
        self.host.data_dir.join("viewer-cache").join(name)
    }

    /// Whether viewer work is queued or running (keeps the tick loop awake).
    pub(crate) fn viewer_ext_pending(&self) -> bool {
        self.code.tools.ext.job.is_some()
            || !self.code.tools.ext.queue.borrow().is_empty()
            || self.code.tools.ext.kernel.pending()
    }

    /// Advance the viewer worker: collect a finished request, then start the next. `true` when
    /// something visible changed.
    pub(crate) fn poll_viewer_ext(&mut self) -> bool {
        let mut changed = self.sync_viewer_ext();
        changed |= self.poll_notebook_kernel();
        if let Some(running) = self.code.tools.ext.job.take() {
            match running.job.poll() {
                JobPoll::Pending => {
                    self.code.tools.ext.job = Some(running);
                    return changed;
                }
                JobPoll::Lost => changed = true,
                JobPoll::Done(outcome) => {
                    self.apply_ext_outcome(outcome);
                    changed = true;
                }
            }
        }
        loop {
            let next = self.code.tools.ext.queue.borrow_mut().pop_front();
            let Some(request) = next else { break };
            if self.ext_request_satisfied(&request) {
                continue;
            }
            self.start_ext_request(request);
            break;
        }
        changed
    }

    fn ext_request_satisfied(&self, request: &Request) -> bool {
        match request {
            Request::PdfInfo { key, .. } => self.code.tools.ext.pdf.has_info(key),
            Request::PdfPage { key, page, dpi, .. } => {
                self.code.tools.ext.pdf.has_page(key, *page, *dpi)
            }
            Request::Media { key, .. } => self.code.tools.ext.media.has(key),
            Request::Mermaid { source } => self.code.tools.ext.mermaid.known(source),
            Request::Svg { key, .. } => self.code.tools.ext.svg.has_document(key),
            Request::SvgRaster { key, width, height } => {
                self.code.tools.ext.svg.has_raster(key, (*width, *height))
            }
        }
    }

    fn start_ext_request(&mut self, request: Request) {
        let dirs = self.code.tools.ext.tool_dirs();
        match request {
            Request::PdfInfo { path, key } => {
                self.code.tools.ext.job = Some(ExtJob {
                    job: Job::spawn(lumen_i18n::inherit(move || Outcome::PdfInfo {
                        info: pdf::read_info(&path),
                        key,
                    })),
                });
            }
            Request::PdfPage {
                path,
                key,
                page,
                dpi,
            } => {
                let out = self.viewer_cache_dir("pdf");
                self.code.tools.ext.job = Some(ExtJob {
                    job: Job::spawn(lumen_i18n::inherit(move || Outcome::PdfPage {
                        result: pdf::render(&path, page, dpi, &out, &dirs),
                        key,
                        page,
                        dpi,
                    })),
                });
            }
            Request::Media { path, key } => {
                self.code.tools.ext.job = Some(ExtJob {
                    job: Job::spawn(lumen_i18n::inherit(move || Outcome::Media {
                        info: media::read_info(&path),
                        key,
                    })),
                });
            }
            Request::Mermaid { source } => {
                self.code.tools.ext.mermaid.mark_pending(&source);
                let out = self.viewer_cache_dir("mermaid");
                let sequence = self.code.tools.ext.mermaid.next_sequence();
                let network = self.code.tools.ext.mermaid.network(&source);
                self.code.tools.ext.job = Some(ExtJob {
                    job: Job::spawn(lumen_i18n::inherit(move || Outcome::Mermaid {
                        result: mermaid::render(&source, &dirs, &out, sequence, network),
                        source,
                    })),
                });
            }
            Request::Svg {
                path,
                key,
                foreground,
            } => {
                self.code.tools.ext.job = Some(ExtJob {
                    job: Job::spawn(lumen_i18n::inherit(move || Outcome::Svg {
                        document: svg::load(&path, foreground),
                        key,
                    })),
                });
            }
            Request::SvgRaster { key, width, height } => {
                if let Some(document) = self.code.tools.ext.svg.document(&key) {
                    self.code.tools.ext.job = Some(ExtJob {
                        job: Job::spawn(lumen_i18n::inherit(move || Outcome::SvgRaster {
                            raster: document.render(width, height),
                            key,
                            size: (width, height),
                        })),
                    });
                }
            }
        }
    }

    fn apply_ext_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::PdfInfo { key, info } => self.code.tools.ext.pdf.set_info(&key, info),
            Outcome::PdfPage {
                key,
                page,
                dpi,
                result,
            } => {
                self.code.tools.ext.pdf.set_page(&key, page, dpi, result);
            }
            Outcome::Media { key, info } => self.code.tools.ext.media.set(&key, info),
            Outcome::Mermaid { source, result } => self.code.tools.ext.mermaid.set(&source, result),
            Outcome::Svg { key, document } => self.code.tools.ext.svg.set_document(key, document),
            Outcome::SvgRaster { key, size, raster } => {
                self.code.tools.ext.svg.set_raster(&key, size, raster);
            }
        }
    }

    /// Reset per-document state when the open viewer file changed, and request the first
    /// round of data for the PDF or media file on screen.
    fn sync_viewer_ext(&mut self) -> bool {
        let pdf_key = self.viewer_pdf_key();
        let media_key = self.viewer_media_key();
        let mut changed = false;
        changed |= self
            .code
            .tools
            .ext
            .pdf
            .sync(pdf_key.as_ref().map(|(key, _)| key.as_str()));
        changed |= self
            .code
            .tools
            .ext
            .media
            .sync(media_key.as_ref().map(|(key, _)| key.as_str()));
        if let Some((key, path)) = pdf_key {
            self.code.tools.ext.want(Request::PdfInfo { path, key });
        }
        if let Some((key, path)) = media_key {
            self.code.tools.ext.want(Request::Media { path, key });
        }
        changed
    }

    /// Launch the OS default application on `path` (relative to the workspace).
    pub(crate) fn open_in_default_app(&mut self, path: &str) -> bool {
        let full = self.ws.cwd.join(path);
        let command = lumen_editor::media_info::default_player_command(
            &full,
            cfg!(target_os = "macos"),
            cfg!(windows),
        );
        match (self.code.tools.ext.launcher)(&command) {
            Ok(()) => {
                self.status = crate::status::StatusMessage::info(lumen_i18n::tr_args(
                    "state.msg.opened_in_default_app_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                    )],
                ));
                true
            }
            Err(err) => {
                self.status = crate::status::StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.cannot_open_default_app_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                false
            }
        }
    }
}
