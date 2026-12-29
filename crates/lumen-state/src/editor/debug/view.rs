//! Read models of the debug panel.

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub line: usize,
}

/// One row of the variables tree (scopes are depth 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarRow {
    pub id: u64,
    pub depth: usize,
    pub name: String,
    pub value: String,
    pub kind: String,
    pub reference: i64,
    pub expanded: bool,
}

/// Where a console line came from; the panel colours by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// The debugger's own notes.
    Console,
    Stdout,
    Stderr,
    /// Adapter output that deserves attention.
    Important,
    /// An expression the user entered.
    Input,
    /// The value of an evaluated expression.
    Result,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLine {
    pub category: Category,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadRow {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchRow {
    pub id: u64,
    pub expr: String,
    pub value: String,
    pub error: bool,
}

/// The list the Debug panel shows under the controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Variables,
    Watch,
    Stack,
    Threads,
    Breakpoints,
}

impl Section {
    /// Every section, in tab order.
    pub const ALL: [Self; 5] = [
        Self::Variables,
        Self::Watch,
        Self::Stack,
        Self::Threads,
        Self::Breakpoints,
    ];

    /// The tab label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Variables => "Variables",
            Self::Watch => "Watch",
            Self::Stack => "Call stack",
            Self::Threads => "Threads",
            Self::Breakpoints => "Breakpoints",
        }
    }

    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::Variables => "variables",
            Self::Watch => "watch",
            Self::Stack => "stack",
            Self::Threads => "threads",
            Self::Breakpoints => "breakpoints",
        }
    }
}

impl DebugState {
    /// The row index of the variable `id`.
    pub(super) fn row_of(&self, id: u64) -> Option<usize> {
        self.vars.iter().position(|row| row.id == id)
    }

    pub(super) fn make_row(&mut self, depth: usize, v: &Value, expanded: bool) -> VarRow {
        self.next_var += 1;
        let text = |key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        VarRow {
            id: self.next_var,
            depth,
            name: text("name"),
            value: text("value"),
            kind: text("type"),
            reference: v
                .get("variablesReference")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            expanded,
        }
    }

    pub(super) fn saved(&self) -> store::Saved {
        store::Saved {
            breakpoints: self.breakpoints.clone(),
            functions: self.function_bps.clone(),
            exceptions: self.exception_filters.clone(),
            watches: self.watches.iter().map(|w| w.expr.clone()).collect(),
        }
    }
}

/// What the Debug panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugView {
    pub phase: Option<Phase>,
    pub adapter: String,
    pub frames: Vec<Frame>,
    pub frame: usize,
    pub vars: Vec<VarRow>,
    pub console: Vec<ConsoleLine>,
    pub breakpoints: usize,
    pub threads: Vec<ThreadRow>,
    /// The thread the stack belongs to.
    pub thread: i64,
    pub watches: Vec<WatchRow>,
    pub breakpoint_rows: Vec<BpRow>,
    pub section: Section,
    /// Rows of the active list scrolled off the top.
    pub scroll: usize,
    pub console_input: String,
    pub console_focus: bool,
    /// Whether a session is running (controls are live).
    pub live: bool,
    /// All sessions of the run (label, phase, live), in switcher order.
    pub sessions: Vec<(String, Option<Phase>, bool)>,
    /// Index of the active session in `sessions`.
    pub active_session: usize,
}

impl State {
    /// The zero-based line the debuggee is stopped at, when it is in the open file.
    pub fn editor_debug_line(&self) -> Option<usize> {
        let editor = self.code.editor.as_ref()?;
        let dbg = &self.code.tools.debug;
        if dbg.phase != Some(Phase::Stopped) {
            return None;
        }
        let frame = dbg.frames.get(dbg.frame)?;
        let (open, stopped) = (
            self.absolute_of(&editor.path),
            self.absolute_of(&frame.path),
        );
        // Adapters report real paths (debugpy: `/private/var/...`), the editor may hold a link.
        let same = open == stopped
            || lumen_common::paths::canonicalize(&open).is_ok_and(|open| {
                lumen_common::paths::canonicalize(&stopped).is_ok_and(|s| s == open)
            });
        same.then_some(frame.line.saturating_sub(1))
    }

    pub fn debug_view(&self) -> Option<DebugView> {
        let dbg = &self.code.tools.debug;
        dbg.open.then(|| DebugView {
            phase: dbg.phase(),
            adapter: dbg.adapter.clone(),
            frames: dbg.frames.clone(),
            frame: dbg.frame,
            vars: dbg.vars.clone(),
            console: dbg.console.clone(),
            breakpoints: dbg.breakpoints.values().map(BTreeMap::len).sum::<usize>()
                + dbg.function_bps.len(),
            threads: dbg.threads.clone(),
            thread: dbg.thread,
            watches: dbg.watches.clone(),
            breakpoint_rows: self.breakpoint_rows(),
            section: dbg.section,
            scroll: dbg.scroll,
            console_input: dbg.console_input.clone(),
            console_focus: dbg.console_focus,
            live: dbg.live(),
            sessions: dbg.session_rows(),
            active_session: dbg.active,
        })
    }

    pub fn debug_panel_open(&self) -> bool {
        self.code.tools.debug.open
    }

    pub(super) fn caret_line(&self) -> Option<usize> {
        let editor = self.code.editor.as_ref()?;
        Some(
            editor.text[..editor.cursor.min(editor.text.len())]
                .matches('\n')
                .count(),
        )
    }

    /// Show the stopped file at its line (and move the caret there).
    pub(super) fn show_debug_position(&mut self, frame: &Frame) {
        if frame.path.is_empty() {
            return;
        }
        let path = self.absolute_of(&frame.path);
        let Ok(root) = lumen_common::paths::canonicalize(&self.ws.cwd) else {
            return;
        };
        let real = lumen_common::paths::canonicalize(&path).unwrap_or(path);
        let Ok(relative) = real.strip_prefix(&root) else {
            return;
        };
        let relative = crate::util::relative_text(relative);
        let current = self.code.editor.as_ref().map(|e| self.absolute_of(&e.path));
        let same = current
            .as_deref()
            .is_some_and(|c| lumen_common::paths::canonicalize(c).is_ok_and(|c| c == real));
        if same {
            self.set_caret_line(frame.line.saturating_sub(1));
        } else {
            self.code.tools.reenter_edit = self.code.edit_mode;
            self.code.tools.goto_after_open = Some((frame.line.saturating_sub(1) as u32, 0));
            self.open_file(&format!("{relative}#L{}", frame.line));
        }
    }

    pub(super) fn set_caret_line(&mut self, line: usize) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let mut at = 0;
        for _ in 0..line {
            at = editor.text[at..].find('\n').map_or(at, |i| at + i + 1);
        }
        self.set_caret(at);
    }
}
