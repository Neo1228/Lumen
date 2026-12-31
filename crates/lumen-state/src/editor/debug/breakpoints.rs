//! Breakpoints: the gutter, the breakpoint list and the `/debug break` family.

use super::*;

/// One row of the Breakpoints list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BpRow {
    pub label: String,
    pub detail: String,
    pub mark: BpMark,
    /// Exception filters toggle; the others open or are removed.
    pub exception: Option<bool>,
}

impl DebugState {
    /// Note which breakpoints of `path` the adapter could not place, and their ids. A
    /// breakpoint the adapter reports on another line moves to that line. Returns whether a
    /// line moved.
    pub(super) fn record_breakpoints(&mut self, path: &Path, body: &Value) -> bool {
        let lines: Vec<usize> = self
            .breakpoints
            .get(path)
            .map(|set| set.keys().copied().collect())
            .unwrap_or_default();
        self.unverified.retain(|(p, _)| p != path);
        let mut moved: Vec<(usize, usize)> = Vec::new();
        for (line, reported) in lines
            .iter()
            .zip(body["breakpoints"].as_array().into_iter().flatten())
        {
            let actual = reported["line"]
                .as_u64()
                .map_or(*line, |l| (l.saturating_sub(1)) as usize);
            if reported["verified"].as_bool() == Some(false) {
                self.unverified.insert((path.to_path_buf(), actual));
            }
            if let Some(id) = reported["id"].as_i64() {
                self.bp_ids.insert(id, (path.to_path_buf(), actual));
            }
            if actual != *line {
                moved.push((*line, actual));
            }
        }
        if moved.is_empty() {
            return false;
        }
        if let Some(old) = self.breakpoints.remove(path) {
            let mut rebuilt = BTreeMap::new();
            for (line, spec) in old {
                let target = moved
                    .iter()
                    .rev()
                    .find(|(from, _)| *from == line)
                    .map_or(line, |(_, to)| *to);
                rebuilt.entry(target).or_insert(spec);
            }
            self.breakpoints.insert(path.to_path_buf(), rebuilt);
        }
        true
    }

    /// Move the breakpoint the adapter reports at a new line (a `breakpoint` event).
    pub(super) fn adjust_breakpoint(&mut self, path: &Path, from: usize, to: usize) {
        if from == to {
            return;
        }
        let was_unverified = self.unverified.remove(&(path.to_path_buf(), from));
        if let Some(lines) = self.breakpoints.get_mut(path)
            && let Some(spec) = lines.remove(&from)
        {
            lines.entry(to).or_insert(spec);
        }
        if was_unverified {
            self.unverified.insert((path.to_path_buf(), to));
        }
    }

    /// The breakpoints, function breakpoints and exception filters as one list.
    pub(super) fn flat_breakpoints(&self) -> Vec<BpEntry> {
        let mut out = Vec::new();
        for (path, lines) in &self.breakpoints {
            for (line, spec) in lines {
                out.push(BpEntry::Source(path.clone(), *line, spec.clone()));
            }
        }
        for (index, _) in self.function_bps.iter().enumerate() {
            out.push(BpEntry::Function(index));
        }
        for (id, _) in &self.exception_options {
            out.push(BpEntry::Exception(id.clone()));
        }
        out
    }
}

#[derive(Clone, Debug)]
pub(super) enum BpEntry {
    Source(PathBuf, usize, BpSpec),
    Function(usize),
    Exception(String),
}

/// What `/debug break` arguments mean.
pub(super) fn parse_bp_tail(tail: &str) -> (Option<usize>, BpSpec) {
    let mut spec = BpSpec::default();
    let mut line = None;
    let words: Vec<&str> = tail.split_whitespace().collect();
    let mut i = 0;
    if let Some(n) = words.first().and_then(|w| w.parse::<usize>().ok()) {
        line = Some(n.saturating_sub(1));
        i = 1;
    }
    // `if`, `hit` and `log` each take the words up to the next keyword.
    let keyword = |w: &str| matches!(w, "if" | "hit" | "log");
    while i < words.len() {
        let key = words[i];
        let mut j = i + 1;
        while j < words.len() && !keyword(words[j]) {
            j += 1;
        }
        let value = words[i + 1..j].join(" ");
        if !value.is_empty() {
            match key {
                "if" => spec.condition = Some(value),
                "hit" => spec.hit_count = Some(value),
                "log" => spec.log_message = Some(value),
                _ => {}
            }
        }
        i = j.max(i + 1);
    }
    (line, spec)
}

/// A DAP variable name usable as a plain identifier in source.
pub(super) fn valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Whether `line` assigns to `name` (`name = …`, `name: Type = …`), not comparing or reading it.
pub(super) fn assigned_on(line: &str, name: &str) -> bool {
    let mut from = 0;
    while let Some(pos) = line[from..].find(name) {
        let start = from + pos;
        let end = start + name.len();
        let before_ok = start == 0
            || line[..start]
                .chars()
                .next_back()
                .is_none_or(|ch| !(ch.is_alphanumeric() || ch == '_' || ch == '.'));
        let after = line[end..].trim_start();
        let assign =
            (after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>"))
                || ["+=", "-=", "*=", "/=", "%=", "&=", "|=", "^="]
                    .iter()
                    .any(|op| after.starts_with(op));
        let annotated = after.starts_with(':')
            && !after.starts_with("::")
            && after
                .split(';')
                .next()
                .is_some_and(|rest| rest.contains('='));
        if before_ok && (assign || annotated) {
            return true;
        }
        from = end;
        if from >= line.len() {
            break;
        }
    }
    false
}

impl State {
    pub(super) fn absolute_of(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.ws.cwd.join(p)
        }
    }

    /// Load the saved breakpoints of the workspace once (and again when the workspace changes).
    pub(super) fn ensure_debug_loaded(&mut self) {
        if self.code.tools.debug.loaded_for.as_deref() == Some(self.ws.cwd.as_path()) {
            return;
        }
        let saved = store::load(&self.host.data_dir, &self.ws.cwd);
        let dbg = &mut self.code.tools.debug;
        dbg.loaded_for = Some(self.ws.cwd.clone());
        dbg.breakpoints = saved.breakpoints;
        dbg.function_bps = saved.functions;
        dbg.exception_filters = saved.exceptions;
        dbg.watches.clear();
        dbg.placed_in.clear();
        for expr in saved.watches {
            dbg.add_watch(&expr);
        }
    }

    pub(super) fn save_debug_state(&mut self) {
        let saved = self.code.tools.debug.saved();
        if let Err(err) = store::save(&self.host.data_dir, &self.ws.cwd, &saved) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.breakpoints_were_not_saved_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
        }
    }

    /// Move the open file's breakpoints with the lines edits pushed up or down.
    pub(super) fn follow_breakpoint_edits(&mut self) -> bool {
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        let path = self.absolute_of(&editor.path);
        let debug = &mut self.code.tools.debug;
        if !debug.breakpoints.contains_key(&path) {
            debug.placed_in.remove(&path);
            return false;
        }
        let Some(old) = debug.placed_in.get(&path) else {
            debug.placed_in.insert(path, editor.text.clone());
            return false;
        };
        if old == &editor.text {
            return false;
        }
        let before: Vec<&str> = old.split('\n').collect();
        let after: Vec<&str> = editor.text.split('\n').collect();
        let Some(lines) = debug.breakpoints.get_mut(&path) else {
            return false;
        };
        let mut moved = false;
        let mut placed = BTreeMap::new();
        for (line, spec) in std::mem::take(lines) {
            let to = follow_line(&before, &after, line);
            moved |= to != line;
            if to != line && debug.unverified.remove(&(path.clone(), line)) {
                debug.unverified.insert((path.clone(), to));
            }
            for (at, placed_at) in debug.bp_ids.values_mut() {
                if *at == path && *placed_at == line {
                    *placed_at = to;
                }
            }
            placed.entry(to).or_insert(spec);
        }
        *lines = placed;
        debug.placed_in.insert(path, editor.text.clone());
        if moved {
            self.save_debug_state();
        }
        moved
    }

    /// Zero-based breakpoint lines of the open file.
    #[cfg(test)]
    pub fn editor_breakpoints(&self) -> Vec<usize> {
        let Some(editor) = self.code.editor.as_ref() else {
            return Vec::new();
        };
        let path = self.absolute_of(&editor.path);
        self.code
            .tools
            .debug
            .breakpoints
            .get(&path)
            .map(|lines| lines.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Breakpoints of the open file with the mark the gutter draws for each.
    pub fn editor_breakpoint_marks(&self) -> Vec<(usize, BpMark)> {
        let Some(editor) = self.code.editor.as_ref() else {
            return Vec::new();
        };
        let path = self.absolute_of(&editor.path);
        let dbg = &self.code.tools.debug;
        dbg.breakpoints
            .get(&path)
            .map(|lines| {
                lines
                    .iter()
                    .map(|(line, spec)| {
                        let mark = if dbg.unverified.contains(&(path.clone(), *line)) {
                            BpMark::Unverified
                        } else {
                            spec.mark()
                        };
                        (*line, mark)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn breakpoint_rows(&self) -> Vec<BpRow> {
        let dbg = &self.code.tools.debug;
        dbg.flat_breakpoints()
            .into_iter()
            .map(|entry| match entry {
                BpEntry::Source(path, line, spec) => {
                    let name = path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let mark = if dbg.unverified.contains(&(path, line)) {
                        BpMark::Unverified
                    } else {
                        spec.mark()
                    };
                    BpRow {
                        label: format!("{name}:{}", line + 1),
                        detail: spec.describe(),
                        mark,
                        exception: None,
                    }
                }
                BpEntry::Function(index) => {
                    let f = &dbg.function_bps[index];
                    BpRow {
                        label: format!("{}()", f.name),
                        detail: f
                            .condition
                            .as_ref()
                            .map_or_else(String::new, |c| format!("if {c}")),
                        mark: if f.condition.is_some() {
                            BpMark::Conditional
                        } else {
                            BpMark::Plain
                        },
                        exception: None,
                    }
                }
                BpEntry::Exception(id) => {
                    let label = dbg
                        .exception_options
                        .iter()
                        .find(|(i, _)| *i == id)
                        .map_or(id.clone(), |(_, l)| l.clone());
                    BpRow {
                        label,
                        detail: "exception".into(),
                        mark: BpMark::Plain,
                        exception: Some(dbg.exception_filters.contains(&id)),
                    }
                }
            })
            .collect()
    }

    /// Breakpoint lines of `path` (the gutter and the debug panel both draw these).
    #[cfg(test)]
    pub fn breakpoints_in(&self, path: &Path) -> Vec<usize> {
        self.code
            .tools
            .debug
            .breakpoints
            .get(path)
            .map(|lines| lines.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Toggle the breakpoint on a zero-based line of the open file (gutter click, Cmd+Opt+B).
    pub fn toggle_breakpoint(&mut self, line: usize) {
        self.ensure_debug_loaded();
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let path = self.absolute_of(&editor.path);
        // Lines shift under edits made since the last tick.
        self.follow_breakpoint_edits();
        let lines = self
            .code
            .tools
            .debug
            .breakpoints
            .entry(path.clone())
            .or_default();
        let added = lines.remove(&line).is_none();
        if added {
            lines.insert(line, BpSpec::default());
        }
        if lines.is_empty() {
            self.code.tools.debug.breakpoints.remove(&path);
        }
        // Remember the text the line number refers to.
        self.follow_breakpoint_edits();
        self.status = if added {
            StatusMessage::success(lumen_i18n::tr_args(
                "state.msg.breakpoint_set_on_line_arg0",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(line + 1))),
                )],
            ))
        } else {
            StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.breakpoint_removed_from_line_arg0",
                &[(
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(line + 1))),
                )],
            ))
        };
        self.breakpoints_changed(&path);
    }

    /// Set (or replace) the breakpoint on a line with its condition, hit count and log message.
    pub(super) fn set_breakpoint_with(&mut self, line: usize, spec: BpSpec) {
        self.ensure_debug_loaded();
        let Some(editor) = self.code.editor.as_ref() else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.open_a_file_in_the_editor_to_set_a_breakpoint",
            ));
            return;
        };
        let path = self.absolute_of(&editor.path);
        let kind = match spec.mark() {
            BpMark::Log => "Log point",
            BpMark::Conditional => "Conditional breakpoint",
            _ => "Breakpoint",
        };
        self.follow_breakpoint_edits();
        self.code
            .tools
            .debug
            .breakpoints
            .entry(path.clone())
            .or_default()
            .insert(line, spec);
        self.follow_breakpoint_edits();
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.kind_set_on_line_arg0",
            &[
                (
                    "kind",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&kind)),
                ),
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(line + 1))),
                ),
            ],
        ));
        self.breakpoints_changed(&path);
    }

    /// Persist and, with a live session, send the breakpoints of `path`.
    pub(super) fn breakpoints_changed(&mut self, path: &Path) {
        self.save_debug_state();
        if self.code.tools.debug.live() {
            self.send_breakpoints(path);
        }
    }

    pub(crate) fn toggle_breakpoint_at_caret(&mut self) {
        let Some(line) = self.caret_line() else {
            return;
        };
        self.toggle_breakpoint(line);
    }

    pub(super) fn send_breakpoints(&mut self, path: &Path) {
        let items: Vec<Value> = self
            .code
            .tools
            .debug
            .breakpoints
            .get(path)
            .map(|set| set.iter().map(|(l, spec)| spec.request_item(*l)).collect())
            .unwrap_or_default();
        let arguments = json!({"source": {"path": path.to_string_lossy()}, "breakpoints": items});
        self.code.tools.debug.send(
            "setBreakpoints",
            arguments,
            Purpose::Breakpoints(path.to_path_buf()),
        );
    }

    pub(super) fn send_function_breakpoints(&mut self) {
        let items: Vec<Value> = self
            .code
            .tools
            .debug
            .function_bps
            .iter()
            .map(|f| {
                let mut item = json!({"name": f.name});
                if let Some(c) = &f.condition {
                    item["condition"] = json!(c);
                }
                item
            })
            .collect();
        self.code.tools.debug.send(
            "setFunctionBreakpoints",
            json!({"breakpoints": items}),
            Purpose::FunctionBreakpoints,
        );
    }

    pub(super) fn send_exception_breakpoints(&mut self) {
        let filters: Vec<&String> = self.code.tools.debug.exception_filters.iter().collect();
        let arguments = json!({"filters": filters});
        self.code.tools.debug.send(
            "setExceptionBreakpoints",
            arguments,
            Purpose::ExceptionBreakpoints,
        );
    }

    /// `/debug break [line] [if <expr>] [hit <n>] [log <message>]`
    pub(super) fn debug_break_command(&mut self, tail: &str) {
        let (line, spec) = parse_bp_tail(tail);
        let Some(line) = line.or_else(|| self.caret_line()) else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.open_a_file_in_the_editor_to_set_a_breakpoint",
            ));
            return;
        };
        if spec == BpSpec::default() {
            self.toggle_breakpoint(line);
        } else {
            self.set_breakpoint_with(line, spec);
        }
    }

    /// `/debug fbreak <function> [if <expr>]`: toggles a breakpoint on a function name.
    pub(super) fn debug_function_break(&mut self, tail: &str) {
        self.ensure_debug_loaded();
        let (name, condition) = match tail.split_once(" if ") {
            Some((n, c)) => (n.trim(), Some(c.trim().to_owned())),
            None => (tail.trim(), None),
        };
        if name.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.debug_fbreak_function_if_expression",
            ));
            return;
        }
        let dbg = &mut self.code.tools.debug;
        if let Some(at) = dbg.function_bps.iter().position(|f| f.name == name) {
            dbg.function_bps.remove(at);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.function_breakpoint_name_removed",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            ));
        } else {
            dbg.function_bps.push(FunctionBp {
                name: name.to_owned(),
                condition,
            });
            self.status = StatusMessage::success(lumen_i18n::tr_args(
                "state.msg.function_breakpoint_on_name",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            ));
        }
        self.save_debug_state();
        if self.code.tools.debug.live() {
            self.send_function_breakpoints();
        }
    }

    /// `/debug exception [<filter>… | off]`: stop on exceptions. Without arguments, the
    /// adapter's filters are listed.
    pub(super) fn debug_exception_command(&mut self, tail: &str) {
        self.ensure_debug_loaded();
        let dbg = &mut self.code.tools.debug;
        let words: Vec<&str> = tail.split_whitespace().collect();
        if words.is_empty() {
            let listed: Vec<String> = if dbg.exception_options.is_empty() {
                dbg.exception_filters.iter().cloned().collect()
            } else {
                dbg.exception_options
                    .iter()
                    .map(|(id, label)| {
                        let on = if dbg.exception_filters.contains(id) {
                            "on"
                        } else {
                            "off"
                        };
                        format!("{id} ({label}, {on})")
                    })
                    .collect()
            };
            self.status = StatusMessage::info(if listed.is_empty() {
                lumen_i18n::tr(
                    "state.msg.no_exception_filters_yet_start_a_session_then_debug_exce_b6c0b29",
                )
            } else {
                lumen_i18n::tr_args(
                    "state.msg.exception_filters_filters_debug_exception_filter_off",
                    &[(
                        "filters",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(listed.join(", ")))),
                    )],
                )
            });
            return;
        }
        if words == ["off"] {
            dbg.exception_filters.clear();
        } else {
            for word in words {
                if !dbg.exception_filters.remove(word) {
                    dbg.exception_filters.insert(word.to_owned());
                }
            }
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.stopping_on_exceptions_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                    &(if self.code.tools.debug.exception_filters.is_empty() {
                        "none".to_owned()
                    } else {
                        self.code
                            .tools
                            .debug
                            .exception_filters
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    }),
                )),
            )],
        ));
        self.save_debug_state();
        if self.code.tools.debug.live() {
            self.send_exception_breakpoints();
        }
    }

    /// DAP function keys: F5 continue, Shift+F5 stop, F9 toggle breakpoint, F10 step over,
    /// F11 step in, Shift+F11 step out. Only while an editor is open or a debug session is live
    /// or its panel is shown, and never over a picker or the terminal.
    pub(crate) fn debug_function_chord(&mut self, chord: lumen_input::Chord) -> bool {
        let lumen_input::ChordKey::F(n) = chord.key else {
            return false;
        };
        let mods = chord.mods;
        if mods.cmd || mods.alt || !matches!(n, 5 | 9..=11) {
            return false;
        }
        let editor = self.code.edit_mode && self.code.editor.is_some();
        let debugging = self.code.tools.debug.live() || self.code.tools.debug.open;
        let blocked = self.palette.picker != PickerKind::None || self.frame.context_menu.is_some();
        if blocked || !(editor || (debugging && !self.terminal_input_active())) {
            return false;
        }
        match (n, mods.shift) {
            (5, false) => self.handle_debug_command("continue"),
            (5, true) => self.handle_debug_command("stop"),
            (9, false) if editor => self.toggle_breakpoint_at_caret(),
            (10, false) => self.handle_debug_command("next"),
            (11, false) => self.handle_debug_command("in"),
            (11, true) => self.handle_debug_command("out"),
            _ => return false,
        }
        true
    }

    pub fn debug_press(&mut self, key: &str) -> bool {
        match key {
            "debug.continue" => self.debug_control("continue"),
            "debug.next" => self.debug_control("next"),
            "debug.in" => self.debug_control("stepIn"),
            "debug.out" => self.debug_control("stepOut"),
            "debug.pause" => self.debug_control("pause"),
            "debug.stop" => self.debug_stop(&lumen_i18n::tr("state.msg.debug_session_stopped")),
            "debug.restart" => self.debug_restart(),
            "debug.close" => {
                self.code.tools.debug.open = false;
                self.code.tools.debug.console_focus = false;
            }
            "debug.console.focus" => self.code.tools.debug.console_focus = true,
            "debug.watch.add" => {
                let dbg = &mut self.code.tools.debug;
                dbg.console_input = "/watch ".into();
                dbg.console_focus = true;
            }
            "debug.scroll.up" => {
                let dbg = &mut self.code.tools.debug;
                dbg.scroll = dbg.scroll.saturating_sub(3);
            }
            "debug.scroll.down" => self.code.tools.debug.scroll += 3,
            _ => {
                if let Some(name) = key.strip_prefix("debug.section.") {
                    let Some(section) = Section::ALL.iter().find(|s| s.id() == name) else {
                        return false;
                    };
                    self.code.tools.debug.section = *section;
                    self.code.tools.debug.scroll = 0;
                } else if let Some(index) = key
                    .strip_prefix("debug.frame.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_select_frame(index);
                } else if let Some(id) = key.strip_prefix("debug.var.").and_then(|n| n.parse().ok())
                {
                    self.debug_toggle_variable(id);
                } else if let Some(id) = key
                    .strip_prefix("debug.thread.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_select_thread(id);
                } else if let Some(id) = key
                    .strip_prefix("debug.watch.rm.")
                    .and_then(|n| n.parse::<u64>().ok())
                {
                    self.debug_remove_watch(id);
                } else if let Some(index) = key
                    .strip_prefix("debug.session.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_switch_session(index);
                } else if let Some(index) = key
                    .strip_prefix("debug.bp.go.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_breakpoint_row(index, false);
                } else if let Some(index) = key
                    .strip_prefix("debug.bp.rm.")
                    .and_then(|n| n.parse().ok())
                {
                    self.debug_breakpoint_row(index, true);
                } else {
                    return false;
                }
            }
        }
        true
    }

    /// A row of the Breakpoints list: open it (or toggle an exception filter), or remove it.
    pub(super) fn debug_breakpoint_row(&mut self, index: usize, remove: bool) {
        let Some(entry) = self
            .code
            .tools
            .debug
            .flat_breakpoints()
            .into_iter()
            .nth(index)
        else {
            return;
        };
        match entry {
            BpEntry::Source(path, line, _) => {
                if remove {
                    if let Some(lines) = self.code.tools.debug.breakpoints.get_mut(&path) {
                        lines.remove(&line);
                        if lines.is_empty() {
                            self.code.tools.debug.breakpoints.remove(&path);
                        }
                    }
                    self.breakpoints_changed(&path);
                } else {
                    let frame = Frame {
                        id: 0,
                        name: String::new(),
                        path: path.to_string_lossy().into_owned(),
                        line: line + 1,
                    };
                    self.show_debug_position(&frame);
                }
            }
            BpEntry::Function(at) => {
                if remove && at < self.code.tools.debug.function_bps.len() {
                    self.code.tools.debug.function_bps.remove(at);
                    self.save_debug_state();
                    if self.code.tools.debug.live() {
                        self.send_function_breakpoints();
                    }
                }
            }
            BpEntry::Exception(id) => self.debug_exception_command(&id),
        }
    }
}
