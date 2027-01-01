//! State behind the PDF, media and Mermaid viewer surfaces: page navigation and zoom, the
//! metadata card with a play button, and rendered diagram blocks. Slow work (reading a document,
//! rasterising a page, running `mmdc`) runs on one worker at a time; the views only read what
//! has arrived and ask for what is missing through interior-mutable request lists.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_documents::Cancel;
use lumen_editor::media_info::PlayerCommand;

use crate::State;

mod kernel;
mod keys;
mod media;
mod mermaid;
mod notebook;
mod opening;
mod pdf;
pub(crate) mod source;
pub(crate) mod svg;

pub use media::MediaSnapshot;
pub use mermaid::MermaidBlockView;
pub use notebook::notebook_image_bytes;
pub(crate) use pdf::PDF_THUMB_STRIP_W;
pub use pdf::{PdfSize, PdfSnapshot, PdfZoom};
pub use svg::SvgSnapshot;

/// One unit of background work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    PdfInfo {
        path: PathBuf,
        key: String,
    },
    PdfPage {
        key: String,
        page: usize,
        size: PdfSize,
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
    /// The text of the SVG file `path`, see [`source`].
    SvgText {
        path: String,
    },
}

/// What a finished request produced.
pub(crate) enum Outcome {
    PdfInfo {
        key: String,
        info: Result<lumen_documents::PdfDocument, lumen_documents::Error>,
    },
    PdfPage {
        key: String,
        page: usize,
        size: PdfSize,
        result: Result<lumen_documents::PdfPage, lumen_documents::Error>,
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
        document: Result<svg::Loaded, lumen_documents::Error>,
    },
    SvgRaster {
        key: String,
        size: (u32, u32),
        raster: Result<lumen_documents::Bitmap, lumen_documents::Error>,
    },
    SvgText {
        path: String,
        read: crate::files::OpenResult,
    },
}

impl Outcome {
    /// Why a document was not drawn, when this is about one.
    fn document_error(&self) -> Option<lumen_documents::Error> {
        match self {
            Self::PdfInfo { info, .. } => info.as_ref().err().copied(),
            Self::PdfPage { result, .. } => result.as_ref().err().copied(),
            Self::Svg { document, .. } => document.as_ref().err().copied(),
            Self::SvgRaster { raster, .. } => raster.as_ref().err().copied(),
            Self::Media { .. } | Self::Mermaid { .. } | Self::SvgText { .. } => None,
        }
    }
}

/// A request running on the worker.
pub(crate) struct ExtJob {
    pub(crate) job: Job<Outcome>,
    request: Request,
    decode: Decode,
}

/// The helper process of a request and the mark that its document is being opened; both end
/// with this. For other requests it does nothing.
#[derive(Default)]
struct Decode {
    cancel: Cancel,
    mark: Option<Arc<opening::Mark>>,
}

/// A picture that has arrived and may not be on screen yet: painting it is the last thing that
/// could end the app, so the mark of its document stays until then.
struct Settling {
    mark: Arc<opening::Mark>,
    /// The view that was built last has the picture.
    taken: Cell<bool>,
}

/// Bytes of decoded pictures of documents that the app holds: all pages, thumbnails and drawings
/// of this process together. The view shows these pixels and keeps none of its own.
pub(crate) const MAX_PICTURE_BYTES: usize = 160 * 1024 * 1024;

impl Drop for Decode {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// After this long a document is asked for again whose helper could not be started.
const RETRY_AFTER: Duration = Duration::from_secs(10);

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
    /// Documents that wait for the person, see [`State::document_is_held`].
    held: Vec<String>,
    /// When to forget failures that say nothing about the document.
    pub(crate) retry_at: Option<Instant>,
    settling: Option<Settling>,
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
            held: Vec::new(),
            retry_at: None,
            settling: None,
        }
    }
}

impl ViewerExt {
    /// None of `workspace`: its programs are started only once the user trusts them.
    pub(crate) fn tool_dirs(&self, workspace: &std::path::Path) -> Vec<PathBuf> {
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
        dirs.retain(|dir| !lumen_common::trust::lies_in(dir, workspace));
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

impl ViewerExt {
    /// The view got a picture of the document on screen.
    fn note_taken(&self) {
        if let Some(settling) = &self.settling {
            settling.taken.set(true);
        }
    }

    /// What a failed try left behind is forgotten when a file is opened again.
    pub(crate) fn forget_failures(&mut self) {
        self.retry_at = None;
        self.pdf.forget_failures(|_| true);
        self.svg.forget_failures(|_| true);
    }

    /// Let documents be asked for again whose helper could not be started a while ago.
    fn forget_passing_failures(&mut self) -> bool {
        if self.retry_at.is_none_or(|at| Instant::now() < at) {
            return false;
        }
        self.retry_at = None;
        self.pdf.forget_failures(lumen_documents::Error::is_passing);
        self.svg.forget_failures(lumen_documents::Error::is_passing);
        true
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
            || self.code.tools.ext.retry_at.is_some()
    }

    /// A view is about to be built.
    pub fn frame_begins(&self) {
        if let Some(settling) = &self.code.tools.ext.settling {
            settling.taken.set(false);
        }
    }

    /// The view that was built last is on the screen: what it painted did not end the app.
    pub fn frame_presented(&mut self) {
        self.code
            .tools
            .ext
            .settling
            .take_if(|settling| settling.taken.get());
    }

    /// End the decode that runs, before the app does.
    pub fn end_documents(&mut self) {
        self.code.tools.ext.job = None;
        self.code.tools.ext.settling = None;
    }

    /// Advance the viewer worker: collect a finished request, then start the next. `true` when
    /// something visible changed.
    pub(crate) fn poll_viewer_ext(&mut self) -> bool {
        let mut changed = self.sync_viewer_ext();
        changed |= self.poll_notebook_kernel();
        changed |= self.code.tools.ext.forget_passing_failures();
        if let Some(running) = self.code.tools.ext.job.take() {
            match running.job.poll() {
                JobPoll::Pending => {
                    if !self.ext_request_wanted(&running.request) {
                        running.decode.cancel.cancel();
                    }
                    self.code.tools.ext.job = Some(running);
                    return changed;
                }
                JobPoll::Lost => changed = true,
                JobPoll::Done(outcome) => {
                    // Only what the viewer took can be painted.
                    if self.apply_ext_outcome(outcome)
                        && let Some(mark) = &running.decode.mark
                    {
                        self.code.tools.ext.settling = Some(Settling {
                            mark: Arc::clone(mark),
                            taken: Cell::new(false),
                        });
                    }
                    changed = true;
                }
            }
        }
        loop {
            let next = self.code.tools.ext.queue.borrow_mut().pop_front();
            let Some(request) = next else { break };
            if self.ext_request_satisfied(&request) || !self.ext_request_wanted(&request) {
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
            Request::PdfPage { key, page, size } => {
                self.code.tools.ext.pdf.has_page(key, *page, *size)
            }
            Request::Media { key, .. } => self.code.tools.ext.media.has(key),
            Request::Mermaid { source } => self.code.tools.ext.mermaid.known(source),
            Request::Svg { key, .. } => self.code.tools.ext.svg.has_document(key),
            Request::SvgText { .. } => !self.source_is_missing(),
            Request::SvgRaster { key, width, height } => {
                self.code.tools.ext.svg.has_raster(key, (*width, *height))
            }
        }
    }

    /// Whether what a drawing is for is still on screen. Zooming and scrolling ask for sizes and
    /// pages faster than they are drawn; only the last ones are.
    fn ext_request_wanted(&self, request: &Request) -> bool {
        let ext = &self.code.tools.ext;
        match request {
            Request::PdfInfo { key, .. } => ext.pdf.is_shown(key),
            Request::PdfPage { key, page, size } => {
                ext.pdf.is_shown(key)
                    && match size {
                        PdfSize::Thumb => ext.pdf.shows_thumb(*page),
                        PdfSize::Page(_) => ext.pdf.shows_page(*page) && *size == self.pdf_size(),
                    }
            }
            Request::Svg { key, .. } => ext.svg.is_asked(key),
            Request::SvgRaster { key, width, height } => {
                ext.svg.is_asked(key) && ext.svg.is_asked_size((*width, *height))
            }
            Request::SvgText { path } => {
                let viewer = self.preview.viewer.as_ref();
                viewer.is_some_and(|viewer| viewer.path == *path)
            }
            Request::Media { .. } | Request::Mermaid { .. } => true,
        }
    }

    /// What holds the decode of `request`, with the mark that it runs.
    fn decode_of(&self, request: &Request) -> Decode {
        let document = match request {
            Request::PdfInfo { path, .. } | Request::Svg { path, .. } => path.clone(),
            Request::PdfPage { .. } => self.ws.cwd.join(self.code.tools.ext.pdf.path()),
            Request::SvgRaster { .. } => self.code.tools.ext.svg.path(),
            Request::Media { .. } | Request::Mermaid { .. } | Request::SvgText { .. } => {
                return Decode::default();
            }
        };
        let held = self.code.tools.ext.settling.as_ref().map(|s| &s.mark);
        let mark = match held.filter(|mark| mark.is_for(&self.host.data_dir, &document)) {
            Some(mark) => Some(Arc::clone(mark)),
            None => opening::Mark::set(&self.host.data_dir, &document).map(Arc::new),
        };
        Decode {
            cancel: Cancel::default(),
            mark,
        }
    }

    fn start_ext_request(&mut self, request: Request) {
        let decode = self.decode_of(&request);
        let cancel = decode.cancel.clone();
        if let Some(job) = self.spawn_ext_request(request.clone(), cancel) {
            self.code.tools.ext.job = Some(ExtJob {
                job,
                request,
                decode,
            });
        }
    }

    /// `None` when what `request` is about is gone.
    fn spawn_ext_request(&mut self, request: Request, cancel: Cancel) -> Option<Job<Outcome>> {
        let ext = &mut self.code.tools.ext;
        if let Request::SvgText { path } = request {
            let root = lumen_common::paths::canonicalize(&self.ws.cwd).ok()?;
            return Some(Job::spawn(lumen_i18n::inherit(move || Outcome::SvgText {
                read: crate::files::read_file_job(root.clone(), root.join(&path), path.clone(), 0),
                path,
            })));
        }
        Some(match request {
            Request::SvgText { .. } => return None,
            Request::PdfInfo { path, key } => {
                Job::spawn(lumen_i18n::inherit(move || Outcome::PdfInfo {
                    info: pdf::open(&path, &cancel),
                    key,
                }))
            }
            Request::PdfPage { key, page, size } => {
                let document = ext.pdf.document_of(&key)?;
                Job::spawn(lumen_i18n::inherit(move || Outcome::PdfPage {
                    result: document.render(page, size.pixels(), &cancel),
                    key,
                    page,
                    size,
                }))
            }
            Request::Media { path, key } => {
                Job::spawn(lumen_i18n::inherit(move || Outcome::Media {
                    info: media::read_info(&path),
                    key,
                }))
            }
            Request::Mermaid { source } => {
                let dirs = ext.tool_dirs(&self.ws.cwd);
                ext.mermaid.mark_pending(&source);
                let sequence = ext.mermaid.next_sequence();
                let network = ext.mermaid.network(&source);
                let out = self.viewer_cache_dir("mermaid");
                Job::spawn(lumen_i18n::inherit(move || Outcome::Mermaid {
                    result: mermaid::render(&source, &dirs, &out, sequence, network),
                    source,
                }))
            }
            Request::Svg {
                path,
                key,
                foreground,
            } => Job::spawn(lumen_i18n::inherit(move || Outcome::Svg {
                document: svg::load(&path, foreground, &cancel),
                key,
            })),
            Request::SvgRaster { key, width, height } => {
                let document = ext.svg.document(&key)?;
                Job::spawn(lumen_i18n::inherit(move || Outcome::SvgRaster {
                    raster: document.render(width, height, &cancel),
                    key,
                    size: (width, height),
                }))
            }
        })
    }

    /// `true` when the viewer has a new picture of a document.
    pub(crate) fn apply_ext_outcome(&mut self, outcome: Outcome) -> bool {
        match outcome.document_error() {
            // Given up because it is not wanted; if it is again, it is asked for again.
            Some(lumen_documents::Error::Cancelled) => return false,
            Some(error) if error.is_passing() => {
                self.code.tools.ext.retry_at = Some(Instant::now() + RETRY_AFTER);
            }
            _ => {}
        }
        let ext = &mut self.code.tools.ext;
        match outcome {
            Outcome::PdfPage {
                key,
                page,
                size,
                result,
            } => return ext.pdf.set_page(&key, page, size, result),
            Outcome::Svg { key, document } => return ext.svg.set_document(key, document),
            Outcome::SvgRaster { key, size, raster } => {
                return ext.svg.set_raster(&key, size, raster);
            }
            Outcome::PdfInfo { key, info } => self.code.tools.ext.pdf.set_info(&key, info),
            Outcome::Media { key, info } => self.code.tools.ext.media.set(&key, info),
            Outcome::Mermaid { source, result } => self.code.tools.ext.mermaid.set(&source, result),
            Outcome::SvgText { path, read } => self.fill_missing_source(&path, read),
        }
        false
    }

    /// The mark of a picture goes when its document leaves the viewer: nothing paints it then.
    fn drop_settled_elsewhere(&mut self) {
        let Some(settling) = &self.code.tools.ext.settling else {
            return;
        };
        let viewer = self.preview.viewer.as_ref();
        let shown = viewer.map(|viewer| self.ws.cwd.join(&viewer.path));
        if shown.is_none_or(|shown| !settling.mark.is_for(&self.host.data_dir, &shown)) {
            self.code.tools.ext.settling = None;
        }
    }

    /// Reset per-document state when the open viewer file changed, and request the first
    /// round of data for the PDF or media file on screen.
    fn sync_viewer_ext(&mut self) -> bool {
        self.drop_settled_elsewhere();
        self.want_missing_source();
        let pdf_key = self.viewer_pdf_key();
        let media_key = self.viewer_media_key();
        let mut changed = false;
        let pdf = &mut self.code.tools.ext.pdf;
        if pdf.sync(pdf_key.as_ref().map(|(path, _)| path.as_str())) {
            changed = true;
            if let Some(stamp) = pdf_key.as_ref().and_then(|(_, full)| pdf::stamp_of(full)) {
                pdf.restamp(stamp);
            }
        }
        changed |= self
            .code
            .tools
            .ext
            .media
            .sync(media_key.as_ref().map(|(key, _)| key.as_str()));
        self.drop_svg_off_screen();
        if let Some((shown, path)) = pdf_key
            && !self.document_is_held(&shown)
        {
            let key = self.code.tools.ext.pdf.key().to_owned();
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
