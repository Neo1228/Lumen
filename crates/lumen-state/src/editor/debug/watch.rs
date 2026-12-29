//! Watch expressions, evaluation, inline values and the console.

use super::*;

impl DebugState {
    pub(super) fn add_watch(&mut self, expr: &str) -> u64 {
        self.next_watch += 1;
        self.watches.push(WatchRow {
            id: self.next_watch,
            expr: expr.to_owned(),
            value: String::new(),
            error: false,
        });
        self.next_watch
    }

    /// Ask the adapter for the value of watch `id` (or of every watch).
    pub(super) fn refresh_watches(&mut self) {
        let frame = self.frames.get(self.frame).map(|f| f.id);
        let items: Vec<(u64, String)> = self
            .watches
            .iter()
            .map(|w| (w.id, w.expr.clone()))
            .collect();
        for (id, expr) in items {
            self.send(
                "evaluate",
                json!({"expression": expr, "frameId": frame, "context": "watch"}),
                Purpose::Watch(id),
            );
        }
    }
}

impl State {
    /// `/debug watch <expression>` adds one; `/debug unwatch <n|expression>` removes one.
    pub(super) fn debug_watch_command(&mut self, tail: &str, remove: bool) {
        self.ensure_debug_loaded();
        let dbg = &mut self.code.tools.debug;
        if tail.is_empty() {
            self.status = StatusMessage::info(if remove {
                lumen_i18n::tr("state.msg.debug_unwatch_number_or_expression")
            } else {
                lumen_i18n::tr("state.msg.debug_watch_expression")
            });
            return;
        }
        if remove {
            let at = tail
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .filter(|n| *n < dbg.watches.len())
                .or_else(|| dbg.watches.iter().position(|w| w.expr == tail));
            match at {
                Some(at) => {
                    let gone = dbg.watches.remove(at);
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.stopped_watching_arg0",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(gone.expr))),
                        )],
                    ));
                }
                None => {
                    self.status = StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.nothing_is_watched_as_tail",
                        &[(
                            "tail",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&tail)),
                        )],
                    ));
                    return;
                }
            }
        } else {
            dbg.add_watch(tail);
            dbg.section = Section::Watch;
            dbg.open = true;
            self.status = StatusMessage::success(lumen_i18n::tr_args(
                "state.msg.watching_tail",
                &[(
                    "tail",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&tail)),
                )],
            ));
        }
        self.save_debug_state();
        if self.code.tools.debug.phase() == Some(Phase::Stopped) {
            self.code.tools.debug.refresh_watches();
        }
    }

    pub(super) fn debug_evaluate(&mut self, expression: &str) {
        let dbg = &mut self.code.tools.debug;
        if expression.is_empty() || !dbg.live() || dbg.phase != Some(Phase::Stopped) {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.evaluate_needs_a_stopped_program_debug_eval_expression",
            ));
            return;
        }
        let frame = dbg.frames.get(dbg.frame).map(|f| f.id);
        dbg.log_as(Category::Input, format!("> {expression}"));
        dbg.send(
            "evaluate",
            json!({"expression": expression, "frameId": frame, "context": "repl"}),
            Purpose::Evaluate,
        );
    }

    /// The inline value shown at the end of a zero-based editor line, when the debugger stopped
    /// in the open file and a local was assigned on it.
    pub fn editor_inline_value(&self, line: usize) -> Option<String> {
        self.code
            .tools
            .debug
            .inline_values
            .iter()
            .find(|(at, _)| *at == line)
            .map(|(_, text)| text.clone())
    }

    /// Recompute the inline local values of the stopped frame in the open file. Values come
    /// from the Locals scope the adapter answered for the current stack frame; each is placed
    /// at the last line up to the stop where the variable is assigned.
    pub(crate) fn refresh_inline_values(&mut self) {
        let dbg = &self.code.tools.debug;
        let Some(editor) = self.code.editor.as_ref() else {
            self.code.tools.debug.inline_values.clear();
            return;
        };
        if dbg.phase != Some(Phase::Stopped) {
            self.code.tools.debug.inline_values.clear();
            return;
        }
        let Some(frame) = dbg.frames.get(dbg.frame) else {
            self.code.tools.debug.inline_values.clear();
            return;
        };
        let (open, stopped) = (
            self.absolute_of(&editor.path),
            self.absolute_of(&frame.path),
        );
        let same = open == stopped
            || lumen_common::paths::canonicalize(&open).is_ok_and(|open| {
                lumen_common::paths::canonicalize(&stopped).is_ok_and(|s| s == open)
            });
        if !same {
            self.code.tools.debug.inline_values.clear();
            return;
        }
        // Locals: rows under a depth-0 scope named like "Locals"; if the adapter names scopes
        // differently, the rows of its first non-global scope.
        let mut locals: Vec<(String, String)> = Vec::new();
        let mut fallback: Vec<(String, String)> = Vec::new();
        let mut fallback_scope: Option<String> = None;
        let mut in_locals = false;
        let mut in_fallback = false;
        for row in &dbg.vars {
            if row.depth == 0 {
                let lower = row.name.to_ascii_lowercase();
                in_locals = lower.contains("local");
                in_fallback = !in_locals
                    && !lower.contains("global")
                    && fallback_scope
                        .as_deref()
                        .is_none_or(|scope| scope == row.name);
                if in_fallback && fallback_scope.is_none() {
                    fallback_scope = Some(row.name.clone());
                }
                continue;
            }
            if row.depth == 1 && !row.name.is_empty() && !row.value.is_empty() {
                if in_locals {
                    locals.push((row.name.clone(), row.value.clone()));
                } else if in_fallback {
                    fallback.push((row.name.clone(), row.value.clone()));
                }
            }
        }
        if locals.is_empty() {
            locals = fallback;
        }
        locals.truncate(60);
        let stop = frame.line.saturating_sub(1);
        let lines: Vec<&str> = editor.text.split('\n').collect();
        if lines.is_empty() {
            self.code.tools.debug.inline_values.clear();
            return;
        }
        let stop = stop.min(lines.len() - 1);
        let mut per_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (name, value) in locals {
            if !valid_ident(&name) {
                continue;
            }
            let found = (0..=stop)
                .rev()
                .find(|&line| assigned_on(lines[line], &name));
            if let Some(line) = found {
                let entry = format!("{name} = {value}");
                let slot = per_line.entry(line).or_default();
                if !slot.contains(&entry) {
                    slot.push(entry);
                }
            }
        }
        let values: Vec<(usize, String)> = per_line
            .into_iter()
            .map(|(line, texts)| (line, texts.join("  ")))
            .collect();
        self.code.tools.debug.inline_values = values;
    }

    /// Expand or collapse a variables row; children are fetched on first expansion.
    pub fn debug_toggle_variable(&mut self, id: u64) {
        let dbg = &mut self.code.tools.debug;
        let Some(at) = dbg.row_of(id) else {
            return;
        };
        let row = dbg.vars[at].clone();
        if row.reference <= 0 {
            return;
        }
        if row.expanded {
            let depth = row.depth;
            let end = dbg.vars[at + 1..]
                .iter()
                .position(|r| r.depth <= depth)
                .map_or(dbg.vars.len(), |n| at + 1 + n);
            dbg.vars.drain(at + 1..end);
            dbg.vars[at].expanded = false;
        } else {
            dbg.vars[at].expanded = true;
            dbg.send(
                "variables",
                json!({"variablesReference": row.reference}),
                Purpose::Variables(id),
            );
        }
    }

    pub(super) fn debug_remove_watch(&mut self, id: u64) {
        self.code.tools.debug.watches.retain(|w| w.id != id);
        self.save_debug_state();
    }

    /// Typed text for the console input of the Debug panel, while it has the focus.
    pub(crate) fn debug_console_key(&mut self, key: &KeyInput) -> bool {
        let dbg = &mut self.code.tools.debug;
        if !dbg.console_focus {
            return false;
        }
        match key {
            KeyInput::Escape => dbg.console_focus = false,
            KeyInput::Text(text) => {
                dbg.console_input
                    .extend(text.chars().filter(|c| !c.is_control()));
                dbg.history_at = None;
            }
            KeyInput::Backspace => {
                dbg.console_input.pop();
            }
            KeyInput::Up | KeyInput::Down => {
                if dbg.history.is_empty() {
                    return true;
                }
                let last = dbg.history.len() - 1;
                let at = match (key, dbg.history_at) {
                    (KeyInput::Up, None) => last,
                    (KeyInput::Up, Some(i)) => i.saturating_sub(1),
                    (_, Some(i)) if i < last => i + 1,
                    _ => {
                        dbg.history_at = None;
                        dbg.console_input.clear();
                        return true;
                    }
                };
                dbg.history_at = Some(at);
                dbg.console_input = dbg.history[at].clone();
            }
            KeyInput::Enter => {
                let line = std::mem::take(&mut dbg.console_input);
                dbg.history_at = None;
                let line = line.trim().to_owned();
                if line.is_empty() {
                    return true;
                }
                if dbg.history.last() != Some(&line) {
                    dbg.history.push(line.clone());
                    if dbg.history.len() > HISTORY_LINES {
                        dbg.history.remove(0);
                    }
                }
                if let Some(command) = line.strip_prefix('/') {
                    self.handle_debug_command(command);
                } else if !self.code.tools.debug.live() {
                    self.status = StatusMessage::info(lumen_i18n::tr(
                        "state.msg.no_debug_session_run_starts_one_watch_expr_adds_a_watch",
                    ));
                } else {
                    self.debug_evaluate(&line);
                }
            }
            _ => return false,
        }
        true
    }
}
