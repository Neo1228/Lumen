//! Input, resize, scrolling, search and selection on a session.

use super::*;

impl TerminalSession {
    /// Queue bytes for the program without touching the view (protocol replies, focus events).
    pub fn send(&self, bytes: &[u8]) {
        if let Some(input) = &self.input {
            let _ = input.send(bytes.to_vec());
        }
    }

    /// Typed input: the view returns to the live screen and a selection is dropped, as in
    /// every terminal.
    pub fn write(&mut self, bytes: &[u8]) {
        {
            let mut emu = self.emu();
            emu.scroll(Scroll::Bottom);
            emu.term.selection = None;
        }
        if self.predict.active() {
            let probe = self.predict_probe();
            self.predict.on_input(bytes, &probe, Instant::now());
        }
        self.send(bytes);
    }

    /// Paste `text`: sanitised, bracketed when the program asked for it, line breaks as CR
    /// otherwise.
    pub fn paste(&mut self, text: &str) {
        let bracketed = self.modes().bracketed_paste;
        self.write(&encode_paste(text, bracketed));
    }

    /// Tell a program that asked for focus reports (DECSET 1004) that the terminal gained or
    /// lost focus. True when something was sent.
    pub fn report_focus(&self, focused: bool) -> bool {
        if !self.modes().focus_events {
            return false;
        }
        self.send(if focused { b"\x1b[I" } else { b"\x1b[O" });
        true
    }

    /// Send a mouse report if the program asked for this kind of event. True when sent.
    pub fn report_mouse(&self, event: MouseEvent) -> bool {
        encode_mouse(event, &self.modes()).is_some_and(|bytes| {
            self.send(&bytes);
            true
        })
    }

    /// A wheel turn of `lines` (positive = towards older output) over cell (`row`, `col`).
    /// The program gets it when it reports the mouse (unless Shift is held) or, on the
    /// alternate screen, as arrow keys; otherwise the view scrolls through the history.
    pub fn wheel(&mut self, lines: i32, row: u16, col: u16, mods: Mods) -> WheelEffect {
        if lines == 0 {
            return WheelEffect::None;
        }
        let modes = self.modes();
        let steps = lines.unsigned_abs().min(20);
        if modes.reports_mouse() && !mods.shift {
            let button = if lines > 0 {
                MouseButton::WheelUp
            } else {
                MouseButton::WheelDown
            };
            let event = MouseEvent {
                button,
                action: MouseAction::Press,
                row,
                col,
                mods,
            };
            for _ in 0..steps {
                self.report_mouse(event);
            }
            return WheelEffect::Sent;
        }
        if modes.alt_screen && modes.alt_scroll && !mods.shift {
            let key = if lines > 0 {
                NamedKey::Up
            } else {
                NamedKey::Down
            };
            let bytes = encode_key(Key::Named(key), Mods::NONE, &modes);
            for _ in 0..steps {
                self.send(&bytes);
            }
            return WheelEffect::Sent;
        }
        let before = self.view_offset();
        self.scroll_view(lines);
        if self.view_offset() == before {
            WheelEffect::None
        } else {
            WheelEffect::Scrolled
        }
    }

    /// The size of one cell in pixels, used to reserve the rows an inline picture covers.
    pub fn set_cell_pixels(&mut self, width: f32, height: f32) {
        self.emu().set_cell_pixels(width, height);
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        let (rows, cols) = clamp_grid(rows, cols);
        if rows == self.rows && cols == self.cols {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        // Screen first, then the PTY: the program redraws for the new size on SIGWINCH.
        self.emu().resize(rows, cols);
        let _ = self.master.resize(pty_size(rows, cols));
        self.shared.changed();
    }

    /// Look for new output, an unfinished synchronized update and the shell's exit. True when
    /// the screen or the exit state changed since the last call.
    pub fn poll(&mut self) -> bool {
        if self.emu().flush_expired_sync() {
            self.shared.changed();
        }
        let generation = self.shared.generation.load(Ordering::Acquire);
        let mut changed = generation != self.seen;
        if changed {
            self.last_output = Instant::now();
        }
        self.seen = generation;
        if !self.foreground_ready.load(Ordering::Acquire) {
            // Latches readiness; the result itself is unused here.
            let _ = self.foreground_busy();
        }
        if self.exit.is_none() && self.reap() {
            changed = true;
        }
        if self.predict.has_pending() {
            let before = self.predict.pending_len();
            let probe = self.predict_probe();
            self.predict.reconcile(&probe, Instant::now());
            changed |= self.predict.pending_len() != before;
        }
        if !self.exited
            && self.exit.is_some()
            && (self.shared.eof.load(Ordering::Acquire)
                || self
                    .reaped_at
                    .is_some_and(|at| at.max(self.last_output).elapsed() >= EXIT_GRACE))
        {
            self.exited = true;
            changed = true;
        }
        changed
    }

    /// Process id of the shell (`None` once it was reaped).
    pub fn process_id(&self) -> Option<u32> {
        if self.exit.is_some() {
            return None;
        }
        self.child.process_id()
    }

    /// Rows of the grid.
    pub const fn rows(&self) -> u16 {
        self.rows
    }

    /// Columns of the grid.
    pub const fn cols(&self) -> u16 {
        self.cols
    }

    /// How the shell ended, once it has.
    /// How long the program has been quiet: time since [`Self::poll`] last saw new output.
    #[must_use]
    pub fn quiet_for(&self) -> Duration {
        self.last_output.elapsed()
    }

    pub fn exit_info(&self) -> Option<&ExitInfo> {
        self.exit.as_ref()
    }

    /// The live screen as text rows, whatever part of the history is being viewed.
    pub fn lines(&self) -> Vec<String> {
        self.emu().live_lines()
    }

    /// History plus live screen as text (newest `max_lines` rows, no trailing blank rows).
    pub fn transcript(&self, max_lines: usize) -> Vec<String> {
        self.emu().transcript(max_lines)
    }

    /// What the program asked of the UI: cursor keys, paste, mouse, focus.
    pub fn modes(&self) -> InputModes {
        self.emu().modes()
    }

    /// Window title the program set (OSC 0/2).
    pub fn title(&self) -> Option<String> {
        lock(&self.shared.title).clone()
    }

    /// Erase the screen and the scrollback. A shell sitting at its prompt is asked to redraw it
    /// (Ctrl-L); a running program and the alternate screen are left alone, they repaint
    /// themselves.
    pub fn clear(&mut self) {
        let alt_screen = self.modes().alt_screen;
        if alt_screen {
            return;
        }
        let busy = self.foreground_busy();
        {
            let mut emu = self.emu();
            emu.scroll(Scroll::Bottom);
            emu.term.selection = None;
            emu.feed(b"\x1b[2J\x1b[3J\x1b[H");
        }
        self.shared.changed();
        if !busy && !self.exited {
            self.send(b"\x0c");
        }
    }

    /// Switch off every input mode a crashed program may have left on (mouse reporting,
    /// bracketed paste, application cursor keys, focus reports, the alternate screen, a hidden
    /// cursor) without touching the shell or the text on screen.
    pub fn reset_input_modes(&mut self) {
        const RESET: &[u8] = b"\x1b[?1l\x1b>\x1b[?9l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1004l\
\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?2004l\x1b[?1049l\x1b[?47l\x1b[?25h\x1b[?7h\x1b[0m\x1b[0 q";
        self.emu().feed(RESET);
        self.shared.changed();
    }

    /// The directory the shell last reported with `OSC 7`, if it ever did.
    pub fn reported_cwd(&self) -> Option<String> {
        lock(&self.shared.cwd).clone()
    }

    /// Text programs asked to copy (OSC 52), oldest first; each is returned once.
    pub fn take_clipboard(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.shared.clipboard))
    }

    /// Bells rung since the last call.
    pub fn take_bells(&self) -> u32 {
        self.shared.bells.swap(0, Ordering::Relaxed)
    }

    /// The live screen, unless nothing was drawn since revision `seen`.
    pub fn screen_text_since(&self, seen: u64) -> Option<(u64, String)> {
        self.emu().screen_text_since(seen)
    }

    /// Program status updates (OSC 7501) seen since the last call.
    pub fn take_program_status(&mut self) -> Vec<ProgramStatusEvent> {
        self.emu().take_program_status()
    }

    /// How many rows the view is scrolled back from the live screen (`0` = live).
    pub fn view_offset(&self) -> usize {
        self.emu().offset()
    }

    /// Rows of history above the live screen.
    pub fn history_len(&self) -> usize {
        self.emu().history()
    }

    /// Scroll the view by `rows`: positive towards older output, negative back down. Clamped
    /// to the history. New output keeps a scrolled view in place; at the bottom it follows.
    pub fn scroll_view(&mut self, rows: i32) {
        self.emu()
            .scroll(Scroll::Delta(rows.clamp(-1_000_000, 1_000_000)));
    }

    /// Jump to the oldest row of the history.
    pub fn scroll_to_top(&mut self) {
        self.emu().scroll(Scroll::Top);
    }

    /// Return the view to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        self.emu().scroll(Scroll::Bottom);
    }

    /// Scroll so that document `line` of a [`TerminalMatch`] is on screen (centred when it
    /// is in the history).
    pub fn reveal_line(&mut self, line: usize) {
        let mut emu = self.emu();
        let history = emu.history();
        let rows = usize::from(emu.rows());
        let target = if line >= history {
            0
        } else {
            (history - line + rows / 2).min(history)
        };
        let delta = i64::try_from(target).unwrap_or(0) - i64::try_from(emu.offset()).unwrap_or(0);
        emu.scroll(Scroll::Delta(i32::try_from(delta).unwrap_or(0)));
    }

    /// Prompt start lines from OSC 133 marks, oldest first (absolute grid coordinates).
    pub fn prompt_lines(&self) -> Vec<i32> {
        self.emu().prompt_lines()
    }

    /// Commands tracked by OSC 133 marks, oldest first.
    pub fn commands(&self) -> Vec<ShellCommand> {
        self.emu().commands().to_vec()
    }

    /// Command lines finished in this session (OSC 133 `B`..`C` text), oldest first.
    pub fn command_history(&self) -> Vec<String> {
        self.emu().command_history()
    }

    /// Scroll to the previous (`older`) or next prompt mark. True when the view moved.
    pub fn jump_prompt(&mut self, older: bool) -> bool {
        let moved = self.emu().jump_prompt(older);
        if moved {
            self.shared.changed();
        }
        moved
    }

    /// Output text of the newest finished command (between `C` and `D` marks), or `None` when
    /// no command finished. Trailing blank rows are dropped.
    pub fn last_command_output(&self) -> Option<String> {
        self.emu().last_command_output()
    }

    /// Every case-insensitive occurrence of `query` in the history and on the live screen,
    /// oldest first (at most 1000).
    pub fn find(&self, query: &str) -> Vec<TerminalMatch> {
        search::find_all(&self.emu(), query)
    }

    /// [`Self::find`] with the case rule and the pattern mode of `options`. An empty query has
    /// no hits; a pattern that does not compile is an error.
    pub fn find_with(
        &self,
        query: &str,
        options: FindOptions,
    ) -> Result<Vec<TerminalMatch>, InvalidPattern> {
        find::find_with(&self.emu(), query, options)
    }

    /// Links (printed URLs and OSC 8 hyperlinks) on the screen as it is currently viewed.
    pub fn links(&self) -> Vec<TerminalLink> {
        search::find_links(&self.emu())
    }

    /// The link under cell (`row`, `col`) of the viewed screen, if any.
    pub fn link_at(&self, row: u16, col: u16) -> Option<TerminalLink> {
        self.links().into_iter().find(|link| {
            link.spans
                .iter()
                .any(|span| span.row == row && (span.start_col..span.end_col).contains(&col))
        })
    }

    /// Begin a selection at cell (`row`, `col`) of the viewed screen; `right_half` says which
    /// half of the cell the pointer is in.
    pub fn select_start(&self, row: u16, col: u16, right_half: bool, kind: SelectKind) {
        self.emu().select_start(row, col, right_half, kind);
        self.shared.changed();
    }

    /// Extend the selection to (`row`, `col`); `row` may lie outside the screen while dragging
    /// past an edge (it is clamped).
    pub fn select_update(&self, row: i32, col: u16, right_half: bool) {
        self.emu().select_update(row, col, right_half);
        self.shared.changed();
    }

    pub fn select_all(&self) {
        self.emu().select_all();
        self.shared.changed();
    }

    pub fn has_selection(&self) -> bool {
        self.emu().selected_text().is_some()
    }

    /// The selected text, `None` when nothing is selected.
    pub fn selected_text(&self) -> Option<String> {
        self.emu().selected_text()
    }

    /// True while a foreground job other than the shell itself owns the terminal.
    /// A tab close asks for confirmation only in this state.
    ///
    /// A shell briefly puts a startup child in the foreground before it has installed its own
    /// job control. That is not a user command, so a session only becomes "busy" after the shell
    /// itself has been observed as the foreground process-group leader once (in [`Self::poll`]
    /// or here). Otherwise a close requested right after opening a shell was intermittently
    /// misread as "a command is running".
    pub fn foreground_busy(&self) -> bool {
        if self.exited {
            return false;
        }
        if let Some(remote) = self.link() {
            return remote.busy();
        }
        self.local_busy()
    }

    #[cfg(unix)]
    fn local_busy(&self) -> bool {
        let (Some(leader), Some(shell)) =
            (self.master.process_group_leader(), self.child.process_id())
        else {
            return false;
        };
        let Ok(leader) = u32::try_from(leader) else {
            return false;
        };
        if leader == shell {
            self.foreground_ready.store(true, Ordering::Release);
            return false;
        }
        self.foreground_ready.load(Ordering::Acquire)
    }

    /// Foreground process-group queries exist only on Unix PTYs. `ConPTY` has no
    /// equivalent, so the shell's own marks say whether a command runs.
    #[cfg(not(unix))]
    fn local_busy(&self) -> bool {
        self.emu().command_running()
    }

    /// The daemon connection, once there is one.
    pub(super) fn link(&self) -> Option<Arc<remote::RemoteLink>> {
        #[cfg(any(unix, windows))]
        if let Some(slot) = &self.deferred {
            return slot.remote();
        }
        self.remote.clone()
    }

    /// Stop the shell and everything it started: its descendants, job-control
    /// background jobs and orphans left in its process group (see
    /// [`lumen_core::proc::kill_process_tree`]). Idempotent.
    ///
    /// A shell that was already reaped has no safe pid to sweep by (it may have
    /// been recycled), so only the PTY teardown applies to its leftovers.
    pub fn kill(&mut self) {
        if let Some(remote) = self.link() {
            if !std::mem::replace(&mut self.killed, true) {
                remote.stop();
            }
            return;
        }
        #[cfg(any(unix, windows))]
        if self
            .deferred
            .as_ref()
            .is_some_and(|slot| slot.kill_pending())
        {
            self.killed = true;
            return;
        }
        if !std::mem::replace(&mut self.killed, true) {
            #[cfg(unix)]
            if !self.reap()
                && let Some(pid) = self.child.process_id()
            {
                let foreground = self.master.process_group_leader();
                lumen_core::proc::kill_process_tree(pid, foreground);
            }
        }
        let _ = self.child.kill();
    }
}

impl TerminalSession {
    /// Drop the input sender and wake the writer so it sees the close flag.
    pub(super) fn close_input(&mut self) {
        if let Some(input) = self.input.take() {
            let _ = input.send(Vec::new());
        }
    }
}
