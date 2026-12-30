//! Scrollback text, prompts and commands.

use super::*;

impl Emulator {
    /// Text of grid line `line` (negative = history), trailing blanks dropped.
    pub(crate) fn line_text(&self, line: Line) -> String {
        let row = &self.term.grid()[line];
        let mut text = String::new();
        for col in 0..self.term.columns() {
            let cell = &row[Column(col)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            text.push(cell.c);
            for mark in cell.zerowidth().into_iter().flatten() {
                text.push(*mark);
            }
        }
        text.truncate(text.trim_end().len());
        text
    }

    /// The live screen as text rows, whatever part of the history is being viewed.
    pub(crate) fn live_lines(&self) -> Vec<String> {
        (0..self.term.screen_lines())
            .map(|row| self.line_text(Line(i32::try_from(row).unwrap_or(i32::MAX))))
            .collect()
    }

    /// History plus live screen as text, without trailing blank rows; at most `max_lines` rows
    /// (the newest).
    pub(crate) fn transcript(&self, max_lines: usize) -> Vec<String> {
        let top = self.term.topmost_line().0;
        let bottom = self.term.bottommost_line().0;
        let mut lines: Vec<String> = (top..=bottom)
            .map(|line| self.line_text(Line(line)))
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let skip = lines.len().saturating_sub(max_lines);
        lines.drain(..skip);
        lines
    }

    /// Prompt start lines, oldest first (absolute grid coordinates).
    pub(crate) fn prompt_lines(&self) -> Vec<i32> {
        self.prompt_marks.clone()
    }

    /// True between a command's `C` mark and its `D` mark or the next prompt.
    #[cfg(any(not(unix), test))]
    pub(crate) fn command_running(&self) -> bool {
        self.pending_started && self.pending_command.is_some()
    }

    /// The live screen as text, unless nothing was drawn since `seen`.
    pub(crate) fn screen_text_since(&self, seen: u64) -> Option<(u64, String)> {
        if self.clock == seen {
            return None;
        }
        let cols = self.term.columns();
        let rows = i32::from(self.rows());
        let text: Vec<String> = (0..rows)
            .map(|row| self.line_text_cols(Line(row), 0, cols))
            .collect();
        Some((self.clock, text.join("\n")))
    }

    /// Commands tracked from the markers, oldest first.
    pub(crate) fn commands(&self) -> &[ShellCommand] {
        &self.commands
    }

    /// Text of grid line `line` between columns `start_col` and `end_col` (exclusive).
    pub(super) fn line_text_cols(&self, line: Line, start_col: usize, end_col: usize) -> String {
        let row = &self.term.grid()[line];
        let cols = self.term.columns();
        let mut text = String::new();
        for col in start_col.min(cols)..end_col.min(cols) {
            let cell = &row[Column(col)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            text.push(cell.c);
            for mark in cell.zerowidth().into_iter().flatten() {
                text.push(*mark);
            }
        }
        text.trim_end().to_owned()
    }

    /// The command line(s) between the `B` mark and the `C` mark of a finished command.
    pub(super) fn command_text(&self, command: &ShellCommand) -> Option<String> {
        let start_line = command.input_line.min(command.output_line);
        let end_line = command.input_line.max(command.output_line);
        let cols = self.term.columns();
        let mut lines: Vec<String> = Vec::new();
        let mut wrapped = false;
        for line in start_line..=end_line {
            let from = if line == command.input_line {
                usize::from(command.input_col)
            } else {
                command
                    .continuations
                    .iter()
                    .find(|(held, _)| *held == line)
                    .map_or(0, |(_, col)| usize::from(*col))
            };
            let to = if line == command.output_line {
                usize::from(command.output_col)
            } else {
                cols
            };
            let text = if line == start_line && line == end_line && to < from {
                self.line_text_cols(Line(line), from, cols)
            } else {
                self.line_text_cols(Line(line), from, to)
            };
            // A row the screen wrapped is the same input line as the row above.
            match lines.last_mut() {
                Some(held) if wrapped => held.push_str(&text),
                _ => lines.push(text),
            }
            wrapped = cols > 0
                && self.term.grid()[Line(line)][Column(cols - 1)]
                    .flags
                    .contains(Flags::WRAPLINE);
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        while lines.first().is_some_and(String::is_empty) {
            lines.remove(0);
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n").trim().to_owned()).filter(|text| !text.is_empty())
        }
    }

    /// Command lines finished in this session (from OSC 133 marks), oldest first.
    pub(crate) fn command_history(&self) -> Vec<String> {
        self.commands
            .iter()
            .filter_map(|command| {
                command
                    .command
                    .clone()
                    .or_else(|| self.command_text(command))
            })
            .collect()
    }

    /// Scroll so `line` sits at the top of the view (clamped to the history).
    pub(crate) fn reveal_line_at_top(&mut self, line: i32) {
        let history = i32::try_from(self.history()).unwrap_or(i32::MAX);
        let target = (-line).clamp(0, history);
        let delta = target - i32::try_from(self.offset()).unwrap_or(0);
        if delta != 0 {
            self.scroll(Scroll::Delta(delta));
        }
    }

    /// Scroll to the previous (`older`) or next prompt mark relative to the view. True when the
    /// view moved.
    pub(crate) fn jump_prompt(&mut self, older: bool) -> bool {
        if self.prompt_marks.is_empty() {
            return false;
        }
        let offset = i32::try_from(self.offset()).unwrap_or(0);
        let reference = -offset;
        let target = if older {
            self.prompt_marks
                .iter()
                .copied()
                .filter(|line| *line < reference)
                .max()
        } else {
            self.prompt_marks
                .iter()
                .copied()
                .filter(|line| *line > reference)
                .min()
        };
        match target {
            Some(line) => {
                let before = self.offset();
                self.reveal_line_at_top(line);
                self.offset() != before
            }
            None if !older => {
                let before = self.offset();
                self.scroll(Scroll::Bottom);
                self.offset() != before
            }
            None => false,
        }
    }

    /// The complete output of the newest finished command (from the `C` marker to the `D`
    /// marker), trailing blank rows dropped.
    pub(crate) fn last_command_output(&self) -> Option<String> {
        let command = self.commands.last()?;
        let start = command.output_line;
        let end = command.end_line?;
        if end < start {
            return Some(String::new());
        }
        let mut lines: Vec<String> = (start..=end)
            .map(|line| self.line_text(Line(line)))
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        Some(lines.join("\n"))
    }
}

/// Mark the cells of search hits that are on the viewed screen.
pub(super) fn mark_matches(
    cells: &mut [Arc<[TerminalCell]>],
    overlay: &Overlay<'_>,
    history: usize,
    offset: usize,
) {
    // Document line (0 = oldest history row) of the first viewed row.
    let first = history.saturating_sub(offset);
    for (index, hit) in overlay.matches.iter().enumerate() {
        let mark = if overlay.current == Some(index) {
            Highlight::Current
        } else {
            Highlight::Found
        };
        for segment in hit.segments() {
            let Some(row) = segment
                .line
                .checked_sub(first)
                .and_then(|row| u16::try_from(row).ok())
                .filter(|row| usize::from(*row) < cells.len())
            else {
                continue;
            };
            edit_span(cells, row, segment.start_col, segment.end_col, |cell| {
                // The current hit wins where hits touch.
                if cell.highlight != Highlight::Current {
                    cell.highlight = mark;
                }
            });
        }
    }
}
