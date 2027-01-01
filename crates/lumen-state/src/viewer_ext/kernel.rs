//! Running notebook cells: one kernel per open notebook, hosted by
//! `lumen_editor::notebook_kernel`; finished cells are applied to the notebook on the next tick.

use std::collections::{BTreeSet, VecDeque};

use lumen_editor::notebook::{self, CellKind};
pub(crate) use lumen_editor::notebook_kernel::KernelProgram;
use lumen_editor::notebook_kernel::{CellRequest, KernelEvent, KernelHost, find_python};
use serde_json::Value;

use crate::State;
use crate::status::StatusMessage;
use crate::tool_trust::ToolThen;
use lumen_i18n::Arg;

#[derive(Debug)]
struct Kernel {
    /// The notebook it serves (workspace-relative) and the kernel it started.
    path: String,
    name: String,
    /// Dropping it stops the worker and the kernel.
    host: KernelHost,
    /// Cells sent and not answered yet.
    running: VecDeque<usize>,
}

#[derive(Debug, Default)]
pub(crate) struct KernelUi {
    kernel: Option<Kernel>,
    /// Test override for the interpreter; `None` finds Python.
    pub(crate) program: Option<KernelProgram>,
}

impl KernelUi {
    pub(crate) fn pending(&self) -> bool {
        self.kernel
            .as_ref()
            .is_some_and(|kernel| !kernel.running.is_empty())
    }
}

impl State {
    /// Run code cell `index` of the open notebook, or every code cell with `None`.
    pub fn notebook_run(&mut self, index: Option<usize>) {
        let Some((path, book)) = self.open_notebook() else {
            return;
        };
        let cells: Vec<CellRequest> = book
            .cells
            .iter()
            .enumerate()
            .filter(|(at, cell)| {
                index.is_none_or(|wanted| wanted == *at)
                    && cell.kind == CellKind::Code
                    && !cell.source.trim().is_empty()
            })
            .map(|(index, cell)| CellRequest {
                index,
                source: cell.source.clone(),
            })
            .collect();
        if cells.is_empty() {
            self.status =
                StatusMessage::info(lumen_i18n::tr("editor_files.notebook.nothing_to_run"));
            return;
        }
        let reusable = self
            .code
            .tools
            .ext
            .kernel
            .kernel
            .as_ref()
            .is_some_and(|kernel| kernel.path == path && kernel.name == book.kernel);
        if !reusable {
            self.code.tools.ext.kernel.kernel = None;
            let found = || find_python(&self.ws.cwd);
            let program = self.code.tools.ext.kernel.program.clone().or_else(found);
            if let Some((python, _)) = &program
                && !self.tool_may_start(python, ToolThen::AgainOutside)
            {
                return;
            }
            match KernelHost::start(program, &book.kernel, &self.ws.cwd) {
                Ok(host) => {
                    self.code.tools.ext.kernel.kernel = Some(Kernel {
                        path,
                        name: book.kernel.clone(),
                        host,
                        running: VecDeque::new(),
                    });
                }
                Err(detail) => {
                    self.notebook_kernel_failed(&detail);
                    return;
                }
            }
        }
        let Some(kernel) = &mut self.code.tools.ext.kernel.kernel else {
            return;
        };
        for request in cells {
            if !kernel.running.contains(&request.index) {
                kernel.running.push_back(request.index);
                kernel.host.run(request);
            }
        }
        self.status = StatusMessage::info(lumen_i18n::tr("editor_files.notebook.running"));
    }

    /// Run the code cell the editor's caret is in.
    pub fn notebook_run_at_caret(&mut self) {
        let Some(index) = self
            .code
            .editor
            .as_ref()
            .filter(|editor| editor.notebook.is_some())
            .map(|editor| notebook::cell_at(&editor.text, editor.cursor))
        else {
            return;
        };
        self.notebook_run(Some(index));
    }

    /// Stop the kernel: the running cell is abandoned and the next run starts clean.
    pub fn notebook_stop_kernel(&mut self) {
        if self.code.tools.ext.kernel.kernel.take().is_some() {
            self.status = StatusMessage::info(lumen_i18n::tr("editor_files.notebook.stopped"));
        }
    }

    /// Whether the open notebook has a kernel.
    #[must_use]
    pub fn notebook_has_kernel(&self) -> bool {
        self.code
            .tools
            .ext
            .kernel
            .kernel
            .as_ref()
            .is_some_and(|kernel| {
                self.preview
                    .viewer
                    .as_ref()
                    .is_some_and(|viewer| viewer.path == kernel.path)
            })
    }

    /// Cells of the open notebook that are running or queued.
    #[must_use]
    pub fn notebook_running_cells(&self) -> BTreeSet<usize> {
        if !self.notebook_has_kernel() {
            return BTreeSet::new();
        }
        self.code
            .tools
            .ext
            .kernel
            .kernel
            .as_ref()
            .map(|kernel| kernel.running.iter().copied().collect())
            .unwrap_or_default()
    }

    fn notebook_kernel_failed(&mut self, detail: &str) {
        self.status = StatusMessage::error(if detail == "jupyter_client" {
            lumen_i18n::tr("editor_files.notebook.no_jupyter")
        } else {
            lumen_i18n::tr_args(
                "editor_files.notebook.kernel_failed",
                &[("detail", Arg::Str(&lumen_i18n::display_arg(&detail)))],
            )
        });
    }

    /// Apply finished cells. True when something visible changed.
    pub(crate) fn poll_notebook_kernel(&mut self) -> bool {
        let Some(kernel) = &mut self.code.tools.ext.kernel.kernel else {
            return false;
        };
        let events = kernel.host.events();
        if events.is_empty() {
            return false;
        }
        let path = kernel.path.clone();
        for event in &events {
            if let KernelEvent::Done { index, .. } = event {
                kernel.running.retain(|running| running != index);
            }
        }
        for event in events {
            match event {
                KernelEvent::Done {
                    index,
                    source,
                    outputs,
                    count,
                } => self.apply_cell_outputs(&path, index, &source, outputs, count),
                KernelEvent::NoPython => {
                    self.code.tools.ext.kernel.kernel = None;
                    self.status =
                        StatusMessage::error(lumen_i18n::tr("editor_files.notebook.no_python"));
                }
                KernelEvent::Failed(detail) => {
                    self.code.tools.ext.kernel.kernel = None;
                    self.notebook_kernel_failed(&detail);
                }
            }
        }
        if !self.code.tools.ext.kernel.pending() && self.code.tools.ext.kernel.kernel.is_some() {
            self.status = StatusMessage::success(lumen_i18n::tr("editor_files.notebook.done"));
        }
        true
    }

    /// Put a cell's results into the notebook: into the buffer while one is open (unsaved, as
    /// in Jupyter), otherwise into the file.
    fn apply_cell_outputs(
        &mut self,
        path: &str,
        index: usize,
        source: &str,
        outputs: Value,
        count: Option<u64>,
    ) {
        if let Some(editor) = self
            .code
            .editor
            .as_mut()
            .filter(|editor| editor.path == path && editor.notebook.is_some())
        {
            if let Some(json) =
                notebook::set_outputs(&editor.disk_text(), index, source, outputs, count)
            {
                editor.notebook = Some(json);
                editor.dirty = true;
                self.bump_notebook_view();
            }
            return;
        }
        let Ok(mut file) =
            lumen_editor::editor::load(&self.ws.cwd, path, crate::editor::NOTEBOOK_MAX_BYTES)
        else {
            return;
        };
        let Some(json) = notebook::set_outputs(&file.disk_text(), index, source, outputs, count)
        else {
            return;
        };
        file.notebook = Some(json.clone());
        if let Err(err) = file.save(&self.ws.cwd) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.save_failed_err",
                &[("err", Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return;
        }
        if let Some(viewer) = self
            .preview
            .viewer
            .as_mut()
            .filter(|viewer| viewer.path == path)
        {
            viewer.lines = std::sync::Arc::new(json.lines().map(str::to_owned).collect());
        }
        self.bump_notebook_view();
    }

    fn bump_notebook_view(&mut self) {
        if let Some(viewer) = &mut self.preview.viewer {
            viewer.rev = viewer.rev.wrapping_add(1);
        }
    }
}
