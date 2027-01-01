//! The question whether Lumen may start a program that lies in the project: a language server in
//! `node_modules/.bin`, the Python of a `.venv`, a formatter of the repository. A confined command
//! can write all of them. Each is asked about once with its path, and again when it changes;
//! until then it does not start, and a line above the editor says so.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use lumen_common::sandbox::{Level, RefusedWrite, Tools, load_level, make_allowed, may_open};
use lumen_common::trust::{PendingTool, grant_tool, grant_write};
use lumen_editor::lsp::MAX_REFUSED;

use crate::State;
use crate::lsp::LspPlan;
use crate::status::StatusMessage;

/// What happens once the user allowed the program.
#[derive(Clone, Debug)]
pub(crate) enum ToolThen {
    /// Start this language server and open the file in it.
    Serve(LspPlan, PathBuf),
    /// The user starts it again themselves; it runs in the sandbox when that is on.
    Again,
    /// The user starts it again themselves, and it runs as they do: their own code.
    AgainOutside,
}

/// What waits for an answer.
#[derive(Clone, Debug)]
pub(crate) enum ToolAsk {
    /// A program of the project may start.
    Start {
        pending: PendingTool,
        then: ToolThen,
    },
    /// A language server may write something in the project.
    /// The download for the compiler check has no server to start again.
    Write {
        refused: RefusedWrite,
        plan: Option<LspPlan>,
    },
}

/// The question and what was answered with "not now" in this session.
#[derive(Debug, Default)]
pub(crate) struct ToolTrust {
    ask: Option<ToolAsk>,
    dismissed: Vec<PendingTool>,
    /// Writes the person was asked about in this session, whatever the answer.
    writes: Vec<PathBuf>,
    /// More of them, to ask about when the question on screen is answered.
    waiting: VecDeque<(RefusedWrite, Option<LspPlan>)>,
}

/// The name the person allows a write for.
fn write_name(plan: Option<&LspPlan>) -> String {
    plan.map_or_else(
        || "cargo".to_owned(),
        |plan| Tools::name_of(plan.binary.as_os_str()),
    )
}

impl State {
    /// How the programs Lumen starts over this project run.
    pub(crate) fn tools(&self) -> Tools {
        Tools::of(&self.ws.cwd, &self.host.data_dir)
    }

    /// Whether `program` may start; when not, the line above the editor asks about it.
    pub(crate) fn tool_may_start(&mut self, program: &Path, then: ToolThen) -> bool {
        let pending = match self.tools().pending(program.as_os_str()) {
            Ok(None) => return true,
            Ok(Some(pending)) => pending,
            Err(why) => {
                self.code.tools.lsp_note = Some(why.clone());
                self.status = StatusMessage::error(why);
                return false;
            }
        };
        let text = self.tool_text(&pending, &then);
        // A server is tried each time a file opens: "not now" holds until it changes. What the
        // user starts is asked about again.
        let quiet = matches!(then, ToolThen::Serve(..))
            && self.code.tools.trust.dismissed.contains(&pending);
        if !quiet {
            let trust = &mut self.code.tools.trust;
            if let Some(ToolAsk::Write { refused, plan }) = trust.ask.take() {
                // It is asked about again after this one.
                trust.writes.retain(|path| *path != refused.path);
                trust.waiting.push_front((refused, plan));
            }
            trust.ask = Some(ToolAsk::Start { pending, then });
            self.status = StatusMessage::info(text.clone());
        }
        self.code.tools.lsp_note = Some(text);
        false
    }

    fn tool_text(&self, pending: &PendingTool, then: &ToolThen) -> String {
        let shown = pending
            .program
            .strip_prefix(&self.ws.cwd)
            .unwrap_or(&pending.program)
            .display()
            .to_string();
        let id = if pending.changed {
            "editor_files.tool.changed"
        } else {
            "editor_files.tool.ask"
        };
        let question =
            lumen_i18n::tr_with(id, &[("program", &lumen_core::visible::reveal(&shown))]);
        let sandboxed = !matches!(then, ToolThen::AgainOutside)
            && load_level(&self.host.data_dir) != Level::Off;
        let access = lumen_i18n::tr(if sandboxed {
            "editor_files.tool.access_sandbox"
        } else {
            "editor_files.tool.access_full"
        });
        let environment = pending.program.ancestors().nth(2);
        let python = environment.is_some_and(|root| root.join("pyvenv.cfg").is_file());
        if python {
            let packages = lumen_i18n::tr("editor_files.tool.python_packages");
            return format!("{question} {access} {packages}");
        }
        format!("{question} {access}")
    }

    /// The question above the editor, while there is one.
    #[must_use]
    pub fn tool_question(&self) -> Option<String> {
        match self.code.tools.trust.ask.as_ref()? {
            ToolAsk::Start { pending, then } => Some(self.tool_text(pending, then)),
            ToolAsk::Write { refused, plan } => Some(self.write_text(refused, plan.as_ref())),
        }
    }

    fn write_text(&self, refused: &RefusedWrite, plan: Option<&LspPlan>) -> String {
        let real = lumen_common::paths::canonicalize(&self.ws.cwd);
        let real = real.unwrap_or_else(|_err| self.ws.cwd.clone());
        let shown = refused.path.strip_prefix(&real).unwrap_or(&refused.path);
        let shown = shown.display().to_string();
        let shown = lumen_core::visible::reveal(&shown);
        let question = lumen_i18n::tr_with(
            "editor_files.tool.write",
            &[("program", &write_name(plan)), ("path", &shown)],
        );
        let covers = if refused.folder || refused.path.is_dir() {
            "editor_files.tool.write_folder"
        } else {
            "editor_files.tool.write_file"
        };
        let forget = lumen_i18n::tr("settings.forget_workspace_trust");
        let covers = lumen_i18n::tr_with(covers, &[("forget", &forget)]);
        format!("{question} {covers}")
    }

    /// The sandbox refused the server of `plan` a write in the project: ask about it once.
    pub(crate) fn tool_was_refused(&mut self, refused: RefusedWrite, plan: Option<LspPlan>) {
        let real = lumen_common::paths::canonicalize(&self.ws.cwd);
        let Some(real) = real.ok().filter(|real| refused.path.starts_with(real)) else {
            // The project was changed since.
            return;
        };
        let trust = &mut self.code.tools.trust;
        if trust.writes.contains(&refused.path) {
            return;
        }
        if trust.writes.len() + trust.waiting.len() >= MAX_REFUSED {
            let program = write_name(plan.as_ref());
            let id = "editor_files.tool.write_more";
            self.code
                .tools
                .fetch
                .say(lumen_i18n::tr_with(id, &[("program", &program)]));
            return;
        }
        if trust.ask.is_some() {
            let known = trust
                .waiting
                .iter()
                .any(|(one, _)| one.path == refused.path);
            if !known {
                trust.waiting.push_back((refused, plan));
            }
            return;
        }
        trust.writes.push(refused.path.clone());
        let text = self.write_text(&refused, plan.as_ref());
        if !may_open(&real, &refused.path) {
            // What starts programs later stays closed, whoever asks.
            self.code.tools.lsp_note = Some(text);
            return;
        }
        self.status = StatusMessage::info(text);
        self.code.tools.trust.ask = Some(ToolAsk::Write { refused, plan });
    }

    /// Ask about the next write that waits for it.
    fn ask_about_next_write(&mut self) {
        while self.code.tools.trust.ask.is_none()
            && let Some((refused, plan)) = self.code.tools.trust.waiting.pop_front()
        {
            self.tool_was_refused(refused, plan);
        }
    }

    /// Allow what was asked about, exactly as it was shown, and go on.
    pub fn tool_allow(&mut self) {
        self.allow_asked();
        self.ask_about_next_write();
    }

    fn allow_asked(&mut self) {
        let Some(ask) = self.code.tools.trust.ask.take() else {
            return;
        };
        let (pending, then) = match ask {
            ToolAsk::Start { pending, then } => (pending, then),
            ToolAsk::Write { refused, plan } => return self.allow_write(&refused, plan),
        };
        if let Err(why) = grant_tool(&self.host.data_dir, &pending) {
            self.status = StatusMessage::error(why);
            // Asked again, about what it is now.
            self.tool_may_start(&pending.program, then);
            return;
        }
        match then {
            ToolThen::Serve(plan, open) if self.editor_abs_path().as_ref() == Some(&open) => {
                self.lsp_start(plan, &open);
            }
            ToolThen::Serve(..) => self.lsp_open_editor(),
            ToolThen::Again | ToolThen::AgainOutside => {
                self.status = StatusMessage::success(lumen_i18n::tr("editor_files.tool.allowed"));
            }
        }
    }

    /// The server gets the path when it starts, so it starts again.
    fn allow_write(&mut self, refused: &RefusedWrite, plan: Option<LspPlan>) {
        let tool = write_name(plan.as_ref());
        let allowed = make_allowed(&self.ws.cwd, refused)
            .and_then(|()| grant_write(&self.host.data_dir, &self.ws.cwd, &tool, &refused.path));
        if let Err(why) = allowed {
            self.status = StatusMessage::error(why);
            return;
        }
        self.code.tools.fetch.again();
        match (plan, self.editor_abs_path()) {
            (Some(plan), Some(open)) => self.lsp_start(plan, &open),
            (Some(_), None) => self.lsp_open_editor(),
            (None, _) => self.run_diagnostics(false),
        }
    }

    /// Leave the program alone. It is not asked about again until it changes.
    pub fn tool_not_now(&mut self) {
        if let Some(ToolAsk::Start { pending, .. }) = self.code.tools.trust.ask.take() {
            self.code.tools.trust.dismissed.push(pending);
        }
        self.ask_about_next_write();
    }

    /// The question about a language server of the project, for a picture of it.
    pub(crate) fn scene_tool_question(&mut self) {
        let pending = PendingTool {
            program: self
                .ws
                .cwd
                .join("node_modules/.bin/typescript-language-server"),
            fingerprint: String::new(),
            changed: false,
        };
        let then = ToolThen::Again;
        self.code.tools.trust.ask = Some(ToolAsk::Start { pending, then });
    }
}
