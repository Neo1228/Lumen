//! Downloading what a project needs, for a language server and the compiler check, which in the
//! sandbox only read the package caches ([`lumen_common::sandbox::Fetch`]). The line above the
//! editor says that it runs, with a way to end it, and what to do where it did not work.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use lumen_common::sandbox::{Fetch, Fetched, Tools};

use crate::State;
use crate::editor::plan_serves;
use crate::lsp::LspPlan;

/// What fetches; another in tests.
pub(crate) type Fetcher = fn(&Tools, &Fetch, &dyn Fn(), &dyn Fn() -> bool) -> Fetched;

enum Step {
    /// Something is missing and is being downloaded now.
    Downloads,
    /// How it ended, and the files as they are since.
    Ended(Fetch, Fetched),
}

struct Running {
    fetch: Fetch,
    plan: Option<LspPlan>,
    rx: Receiver<Step>,
    stop: Arc<AtomicBool>,
    downloads: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The download that runs, and those that are done and hold until a manifest or lock file changes.
#[derive(Default)]
pub(crate) struct ToolFetch {
    running: Option<Running>,
    done: Vec<Fetch>,
    /// What went wrong, until the person closes it.
    note: Option<String>,
    /// Programs whose refusal outside the project was told.
    told: Vec<String>,
    pub(crate) fetcher: Option<Fetcher>,
}

impl ToolFetch {
    pub(crate) fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Say `text` until the person closes it.
    pub(crate) fn say(&mut self, text: String) {
        self.note = Some(text);
    }

    /// Look again the next time, though nothing changed.
    pub(crate) fn again(&mut self) {
        self.done.clear();
    }
}

/// A line above the editor about a program, without a question in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolNotice {
    pub text: String,
    /// It is about something that runs and can be cancelled.
    pub running: bool,
}

impl State {
    /// See that what `program` needs for `near` is there. Returns whether that is still going on.
    pub(crate) fn tool_fetch(
        &mut self,
        program: &OsStr,
        near: &Path,
        plan: Option<LspPlan>,
    ) -> bool {
        let tools = self.tools();
        let Some(fetch) = tools.fetch_for(program, near) else {
            return false;
        };
        let state = &mut self.code.tools.fetch;
        if let Some(running) = &state.running
            && running.fetch == fetch
        {
            return true;
        }
        if state.done.contains(&fetch) {
            return false;
        }
        let fetcher = state.fetcher.unwrap_or(Tools::fetch);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&stop);
        let wanted = fetch.clone();
        std::thread::spawn(lumen_i18n::inherit(move || {
            let begins = || {
                let _ = tx.send(Step::Downloads);
                lumen_core::jobs::notify_completion();
            };
            let ended = fetcher(&tools, &wanted, &begins, &|| asked.load(Ordering::Relaxed));
            let _ = tx.send(Step::Ended(wanted.now(), ended));
            lumen_core::jobs::notify_completion();
        }));
        state.note = None;
        state.running = Some(Running {
            fetch,
            plan,
            rx,
            stop,
            downloads: false,
        });
        true
    }

    /// Take what a download says. Returns whether something visible changed.
    pub(crate) fn poll_tool_fetch(&mut self) -> bool {
        let Some(running) = self.code.tools.fetch.running.as_mut() else {
            return false;
        };
        match running.rx.try_recv() {
            Ok(Step::Downloads) => {
                running.downloads = true;
                true
            }
            Ok(Step::Ended(now, ended)) => {
                let plan = running.plan.clone();
                self.code.tools.fetch.running = None;
                self.tool_fetched(now, ended, plan);
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.code.tools.fetch.running = None;
                self.check_after_fetch();
                true
            }
        }
    }

    fn tool_fetched(&mut self, fetch: Fetch, ended: Fetched, plan: Option<LspPlan>) {
        let command = fetch.manager.command();
        let state = &mut self.code.tools.fetch;
        state.done.retain(|done| done.folder != fetch.folder);
        state.done.push(fetch);
        match ended {
            Fetched::Nothing | Fetched::Cancelled => {}
            Fetched::Changed => {
                if let Some(plan) = plan {
                    self.lsp_start_again(&plan);
                }
            }
            Fetched::Refused(writes) => {
                for refused in writes {
                    self.tool_was_refused(refused, plan.clone());
                }
            }
            Fetched::NoNetwork => {
                let id = "editor_files.tool.no_network";
                state.note = Some(lumen_i18n::tr_with(id, &[("command", &command)]));
            }
            Fetched::Missing(why) => {
                let why = lumen_editor::diagnostics::first_lines(&why);
                let why = lumen_core::visible::reveal(&why);
                let id = "editor_files.tool.not_fetched";
                let parts: [(_, &dyn std::fmt::Display); 2] =
                    [("command", &command), ("why", &why)];
                state.note = Some(lumen_i18n::tr_with(id, &parts));
            }
        }
        self.check_after_fetch();
    }

    /// The server of `plan` read its project without the dependencies: start it anew.
    fn lsp_start_again(&mut self, plan: &LspPlan) {
        if let Some(index) = self.lsp_parked_for(&plan.language) {
            let parked = self.code.tools.lsp_x.parked.remove(index);
            std::thread::spawn(move || drop(parked));
        }
        let active = self.code.tools.lsp_plan.as_ref();
        if active.is_some_and(|active| plan_serves(active, &plan.language))
            && let Some(session) = self.code.tools.lsp.as_ref()
        {
            let reopen = session.open_documents();
            self.lsp_stop_session();
            self.code.tools.lsp_reopen = reopen;
            self.lsp_restart();
        }
    }

    /// The sandbox refused `plan`'s server the write of `path`, which is not in the project.
    pub(crate) fn tool_was_refused_elsewhere(&mut self, path: &Path, plan: &LspPlan) {
        let near = self
            .editor_abs_path()
            .unwrap_or_else(|| self.ws.cwd.clone());
        // Most often a package that is missing: it is fetched, or a note says why not.
        if self.tool_fetch(plan.binary.as_os_str(), &near, Some(plan.clone())) {
            return;
        }
        let program = Tools::name_of(plan.binary.as_os_str());
        let state = &mut self.code.tools.fetch;
        if state.note.is_some() || state.told.contains(&program) {
            return;
        }
        let path = path.display().to_string();
        let path = lumen_core::visible::reveal(&path);
        state.note = Some(lumen_i18n::tr_with(
            "editor_files.tool.elsewhere",
            &[("program", &program), ("path", &path)],
        ));
        state.told.push(program);
    }

    /// What the line above the editor says when it does not ask.
    #[must_use]
    pub fn tool_notice(&self) -> Option<ToolNotice> {
        let state = &self.code.tools.fetch;
        if let Some(running) = state.running.as_ref().filter(|running| running.downloads) {
            let command = running.fetch.manager.command();
            return Some(ToolNotice {
                text: lumen_i18n::tr_with("editor_files.tool.fetching", &[("command", &command)]),
                running: true,
            });
        }
        let text = state.note.clone()?;
        Some(ToolNotice {
            text,
            running: false,
        })
    }

    /// Cancel the download that runs, or close the line.
    pub fn tool_notice_close(&mut self) {
        let state = &mut self.code.tools.fetch;
        match &state.running {
            Some(running) if running.downloads => running.stop.store(true, Ordering::Relaxed),
            _ => state.note = None,
        }
    }

    /// The line where nothing may be downloaded, for a picture of it.
    pub(crate) fn scene_tool_notice(&mut self) {
        let command = lumen_common::sandbox::Manager::Cargo.command();
        let id = "editor_files.tool.no_network";
        self.code.tools.fetch.note = Some(lumen_i18n::tr_with(id, &[("command", &command)]));
    }
}
