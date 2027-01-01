//! The question whether Lumen may start a program that lies in the project: a language server in
//! `node_modules/.bin`, the Python of a `.venv`, a formatter of the repository. A confined command
//! can write all of them. Each is asked about once with its path, and again when it changes;
//! until then it does not start, and a line above the editor says so.

use std::path::{Path, PathBuf};

use lumen_common::sandbox::Tools;
use lumen_common::trust::{PendingTool, grant_tool};

use crate::State;
use crate::lsp::LspPlan;
use crate::status::StatusMessage;

/// What happens once the user allowed the program.
#[derive(Clone, Debug)]
pub(crate) enum ToolThen {
    /// Start this language server and open the file in it.
    Serve(LspPlan, PathBuf),
    /// The user starts it again themselves.
    Again,
}

/// The program waiting for an answer.
#[derive(Clone, Debug)]
pub(crate) struct ToolAsk {
    pending: PendingTool,
    then: ToolThen,
}

/// The question and what was answered with "not now" in this session.
#[derive(Debug, Default)]
pub(crate) struct ToolTrust {
    ask: Option<ToolAsk>,
    dismissed: Vec<PendingTool>,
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
        let text = self.tool_text(&pending);
        // A server is tried each time a file opens: "not now" holds until it changes. What the
        // user starts is asked about again.
        let quiet = matches!(then, ToolThen::Serve(..))
            && self.code.tools.trust.dismissed.contains(&pending);
        if !quiet {
            self.code.tools.trust.ask = Some(ToolAsk { pending, then });
            self.status = StatusMessage::info(text.clone());
        }
        self.code.tools.lsp_note = Some(text);
        false
    }

    fn tool_text(&self, pending: &PendingTool) -> String {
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
        lumen_i18n::tr_with(id, &[("program", &lumen_core::visible::reveal(&shown))])
    }

    /// The question above the editor, while there is one.
    #[must_use]
    pub fn tool_question(&self) -> Option<String> {
        let ask = self.code.tools.trust.ask.as_ref()?;
        Some(self.tool_text(&ask.pending))
    }

    /// Trust the program that was asked about, exactly as it was shown, and go on.
    pub fn tool_allow(&mut self) {
        let Some(ask) = self.code.tools.trust.ask.take() else {
            return;
        };
        if let Err(why) = grant_tool(&self.host.data_dir, &ask.pending) {
            self.status = StatusMessage::error(why);
            // Asked again, about what it is now.
            self.tool_may_start(&ask.pending.program, ask.then);
            return;
        }
        match ask.then {
            ToolThen::Serve(plan, open) if self.editor_abs_path().as_ref() == Some(&open) => {
                self.lsp_start(plan, &open);
            }
            ToolThen::Serve(..) => self.lsp_open_editor(),
            ToolThen::Again => {
                self.status = StatusMessage::success(lumen_i18n::tr("editor_files.tool.allowed"));
            }
        }
    }

    /// Leave the program alone. It is not asked about again until it changes.
    pub fn tool_not_now(&mut self) {
        if let Some(ask) = self.code.tools.trust.ask.take() {
            self.code.tools.trust.dismissed.push(ask.pending);
        }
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
        self.code.tools.trust.ask = Some(ToolAsk { pending, then });
    }
}
