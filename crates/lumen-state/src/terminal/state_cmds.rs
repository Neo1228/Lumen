//! Commands on the running shell: copy, scroll, send, restart and polling.

use super::*;

impl State {
    /// The agent the Restart button of a stopped screen would resume.
    pub fn terminal_resume_agent(&self) -> Option<&str> {
        let agent = self.terms.term.restored.as_ref()?.agent.as_ref()?;
        self.agent_cli(&agent.id).map(|cli| cli.name)
    }

    pub fn terminal_restart(&mut self) {
        self.sync_terminal_pane();
        if let Some(remote) = self.terminal_remote() {
            self.reconnect_remote_terminal(&remote);
            return;
        }
        let had_session = match self.terms.term.session.take() {
            Some(mut session) => {
                session.kill();
                true
            }
            None => false,
        };
        // A stopped agent screen restarts the agent, in its own conversation when it had one.
        let stopped_agent = self
            .terms
            .term
            .restored
            .as_ref()
            .filter(|snapshot| snapshot.source != "daemon")
            .and_then(|snapshot| snapshot.agent.clone())
            .filter(|_| self.terms.term.session.is_none());
        if let Some(agent) = stopped_agent {
            self.terms.term.forget_restored();
            self.terms.terminal_error = None;
            match &agent.session {
                Some(session) => self.resume_agent_session(&agent.id, session),
                None => self.launch_agent_cli(&agent.id),
            };
            return;
        }
        // "Restart" on a restored screen must not end a daemon shell that is still running.
        let rejoin = !had_session
            && self
                .terms
                .term
                .restored
                .as_ref()
                .is_some_and(|snapshot| snapshot.source == "daemon");
        self.terms.term.forget_restored();
        self.terms.terminal_error = None;
        let (rows, cols) = self.terminal_grid_size();
        let started = if rejoin {
            self.open_configured_shell(rows, cols)
        } else {
            self.spawn_configured_shell(rows, cols)
        };
        match started {
            Ok(session) => {
                self.terms.term.session = Some(session);
                self.terms.term.run_of = None;
                self.terms.term.grid = (rows, cols);
                self.terms.term.dirty = true;
                self.status = StatusMessage::info(lumen_i18n::tr("state.msg.terminal_restarted"));
            }
            Err(err) => {
                self.terms.terminal_error = Some(lumen_i18n::error_text::localize(&err));
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.terminal_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
        }
        self.mark_dirty();
    }

    /// Jump to the previous (`older`) or next prompt marker from OSC 133 shell integration.
    pub fn terminal_jump_prompt(&mut self, older: bool) -> bool {
        self.sync_terminal_pane();
        let moved = self
            .terms
            .term
            .session
            .as_mut()
            .is_some_and(|session| session.jump_prompt(older));
        if moved {
            self.terms.term.hover = None;
            self.terms.term.dirty = true;
        }
        moved
    }

    /// Copy the output of the last finished command (`C`..`D` OSC 133 marks) to the clipboard.
    pub fn terminal_copy_last_output(&mut self) {
        self.sync_terminal_pane();
        let output = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(TerminalSession::last_command_output);
        let Some(output) = output else {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.no_finished_command_output_yet"));
            return;
        };
        if output.is_empty() {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.last_command_produced_no_output"));
            return;
        }
        let count = output.chars().count();
        self.status = StatusMessage::from(if self.clipboard_set(&output) {
            lumen_i18n::tr_args(
                "a11y_i18n.plural.state.msg.copied_last_command_output_count_characters",
                &[(
                    "count",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
                )],
            )
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Scroll the terminal view through its history: positive rows go towards older output.
    /// True when the view moved (a redraw is due).
    pub fn terminal_scroll(&mut self, rows: i32) -> bool {
        let Some(terminal) = self.terms.term.session.as_mut() else {
            return false;
        };
        let before = terminal.view_offset();
        terminal.scroll_view(rows);
        terminal.view_offset() != before
    }

    /// Jump the view back to the live screen when the user types and the setting is on.
    pub(crate) fn terminal_snap_to_bottom(&mut self) {
        if !self.pane_prefs().terminal_scroll_on_input {
            return;
        }
        if let Some(session) = self.terms.term.session.as_mut()
            && session.view_offset() > 0
        {
            session.scroll_to_bottom();
            self.terms.term.dirty = true;
        }
    }

    /// Selected terminal text as it goes on the clipboard: with "trim indentation on copy" the
    /// leading whitespace every non-blank line shares is removed.
    pub(crate) fn terminal_copy_payload(&self, text: String) -> String {
        if self.pane_prefs().terminal_trim_indent_copy {
            trim_shared_indent(&text)
        } else {
            text
        }
    }

    pub(crate) fn terminal_send(&mut self, bytes: &[u8]) {
        self.sync_terminal_pane();
        if let Some(terminal) = self.terms.term.session.as_mut() {
            terminal.write(bytes);
        }
        if self.terms.term.broadcast {
            for pane in self.terms.term_panes.values_mut() {
                if pane.broadcast
                    && let Some(terminal) = pane.session.as_mut()
                {
                    terminal.write(bytes);
                }
            }
        }
    }

    pub fn terminal_screen(&self) -> Option<TerminalScreen> {
        if let Some(terminal) = self.terms.term.session.as_ref() {
            return Some((
                terminal.lines(),
                terminal.cursor(),
                terminal.cursor_visible(),
                terminal.exited,
            ));
        }
        self.terms
            .term
            .restored
            .as_ref()
            .map(|snapshot| (snapshot.scrollback.clone(), snapshot.cursor, false, true))
    }

    /// The toolbar's copy button and the context menu: the whole terminal output (history and
    /// screen), or what is on the restored screen.
    pub fn terminal_copy(&mut self) {
        self.sync_terminal_pane();
        let text = match self.terms.term.session.as_ref() {
            Some(session) => session.transcript(TRANSCRIPT_LINES).join("\n"),
            None => self
                .terminal_screen()
                .map(|(lines, ..)| lines.join("\n"))
                .unwrap_or_default(),
        };
        let ok = self.clipboard_set(&text);
        self.status = StatusMessage::from(if ok {
            lumen_i18n::tr("state.msg.copied_terminal_output")
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Cmd+C: copy the selection; with nothing selected the shell gets Ctrl+C, as in iTerm2 and
    /// Terminal.app's "interrupt" behaviour on an empty selection.
    pub(crate) fn terminal_copy_or_interrupt(&mut self) {
        let selected = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(TerminalSession::selected_text);
        match selected {
            Some(text) => {
                let text = self.terminal_copy_payload(text);
                let count = text.chars().count();
                self.status = StatusMessage::from(if self.clipboard_set(&text) {
                    lumen_i18n::tr_args(
                        "a11y_i18n.plural.state.msg.copied_count_characters",
                        &[(
                            "count",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&count)),
                        )],
                    )
                } else {
                    crate::status::copy_failed().to_owned()
                });
            }
            None => self.terminal_send(b"\x03"),
        }
    }

    /// The terminal has the keyboard (its cursor is drawn solid, focus events go to the program).
    pub fn terminal_has_focus(&self) -> bool {
        self.terminal_input_active()
    }

    /// The "jump to bottom" chip: back to the live screen.
    pub fn terminal_jump_to_bottom(&mut self) {
        self.sync_terminal_pane();
        if let Some(session) = self.terms.term.session.as_mut() {
            session.scroll_to_bottom();
        }
        self.terms.term.hover = None;
    }

    /// Cmd+A: select the whole scrollback and screen.
    pub(crate) fn terminal_select_all(&mut self) {
        if let Some(session) = self.terms.term.session.as_ref() {
            session.select_all();
        }
    }

    /// Typed text reaches the shell as keystrokes; a multi-character or multi-line chunk is a
    /// paste (the window delivers a clipboard paste as one `Text`), which is sanitised and
    /// bracketed when the program asked for it.
    pub(crate) fn terminal_text(&mut self, text: &str) {
        self.terms.term.preedit.clear();
        self.terminal_snap_to_bottom();
        // A JIS keyboard's yen key types U+00A5; shells want the backslash it stands for.
        if self.pane_prefs().terminal_jis_yen && matches!(text, "\u{a5}" | "\u{ffe5}") {
            self.terminal_send(b"\\");
            return;
        }
        let is_paste = text.chars().nth(1).is_some() || text.contains(['\n', '\r']);
        if is_paste {
            if text.contains(['\n', '\r']) {
                self.terminal_request_paste(text);
            } else {
                self.terminal_paste_now(text);
            }
        } else {
            self.terminal_send(text.as_bytes());
        }
    }

    /// `/terminal close`, same as the tab's close button (asks once while a command runs) and
    /// says what happened.
    pub(crate) fn terminal_close_command(&mut self) {
        if !self.terminal_tab_open() {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.no_terminal_is_open"));
            return;
        }
        self.close_tab(crate::tabs::TERMINAL_TAB);
        if self.terms.term.session.is_none() && !self.terminal_tab_open() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.terminal_closed"));
        }
    }

    /// Resize the PTY to the drawn grid, pull its output, answer its requests (title,
    /// clipboard, theme colours, focus) and snapshot it about once a second. True when the
    /// frame changes.
    /// Raise the in-app and (when allowed) desktop notification for a terminal bell.
    pub(super) fn record_terminal_bell(&mut self, detail: &str) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let cwd = self.ws.cwd.clone();
        let title = lumen_i18n::tr("state.msg.terminal_bell_2");
        self.push_inbox(&title, detail, "bell", &session_id);
        self.push_toast(
            crate::notify::ToastKind::Test,
            &title,
            detail,
            &session_id,
            None,
        );
        let _ = self.dispatch_desktop("bell", &cwd, &title, detail, false);
    }

    /// Poll inactive terminal tabs once a second so an exited shell is still reaped without
    /// taking the emulator locks at the active-tab cadence.
    pub(super) fn sync_inactive_terminal_tabs(&mut self, now: Instant) -> u32 {
        let mut bells = 0_u32;
        for tab in &mut self.terms.term.tabs {
            let due = tab
                .last_poll
                .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(1));
            if !due {
                continue;
            }
            tab.last_poll = Some(now);
            if let Some(session) = tab.session.as_mut() {
                let _ = session.poll();
                bells = bells.saturating_add(session.take_bells());
            }
        }
        bells
    }

    /// Status line and bell record for a terminal bell.
    pub(super) fn announce_terminal_bell(&mut self, focused: bool) {
        if !focused {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.terminal_bell"));
        }
        if !focused || !self.window_focused() {
            let detail = self
                .terminal_cwd_label()
                .map(|cwd| {
                    lumen_i18n::tr_args(
                        "state.msg.bell_in_cwd",
                        &[(
                            "cwd",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(cwd))),
                        )],
                    )
                })
                .unwrap_or_else(|| lumen_i18n::tr("state.msg.bell_in_terminal"));
            self.record_terminal_bell(&detail);
        }
    }

    pub(crate) fn poll_terminal_session(&mut self) -> bool {
        self.sync_terminal_pane();
        self.sync_parked_terminals();
        if self.terms.term.session.is_none()
            && self.terms.term.tabs.is_empty()
            && self.terms.term.restored.is_none()
            && self.terms.term.group != PRIMARY_GROUP
        {
            return false;
        }
        // Inactive terminal tabs still need polling so an exited shell is reaped and its screen
        // refresh/exit state is kept current without a visible frame.
        let mut bells = self.sync_inactive_terminal_tabs(Instant::now());
        if self.terms.term.session.is_none() {
            return false;
        }
        if self
            .terms
            .term
            .mobile_viewport
            .is_some_and(|fit| fit.restore_at.is_some_and(|at| Instant::now() >= at))
        {
            self.restore_mobile_viewport();
        }
        let mut changed = false;
        if self
            .terms
            .term
            .bell_flash
            .is_some_and(|at| at.elapsed() >= BELL_FLASH)
        {
            self.terms.term.bell_flash = None;
            changed = true;
        }
        let (rows, cols) = self.terminal_grid_size();
        if let (Some(grid), Some(terminal)) = (
            self.reported_terminal_grid(),
            self.terms.term.session.as_mut(),
        ) {
            terminal.set_cell_pixels(grid.cell_w, grid.row_h);
        }
        if self.terms.term.grid != (rows, cols) {
            self.terms.term.grid = (rows, cols);
            if let Some(terminal) = self.terms.term.session.as_mut() {
                terminal.resize(rows, cols);
            }
            self.terms.term.dirty = true;
            changed = true;
        }
        let colors = self.terminal_colors();
        let defaults = lumen_terminal::terminal::DefaultColors {
            foreground: colors.foreground,
            background: colors.background,
        };
        let mut output = false;
        let focused = self.terminal_input_active();
        let sync_focus = self.terms.term.focus_reported != Some(focused);
        self.terms.term.focus_reported = Some(focused);
        let allow_osc52 = self.pane_prefs().terminal_allow_osc52;
        let render = {
            let prefs = self.pane_prefs();
            lumen_terminal::terminal::RenderOptions {
                bold_bright: prefs.terminal_bold_bright,
                // Automatic keeps text readable (3:1); Custom asks for AA body text (4.5:1).
                min_contrast: match prefs.terminal_contrast {
                    0 => 3.0,
                    2 => 4.5,
                    _ => 0.0,
                },
            }
        };
        if let Some(terminal) = self.terms.term.session.as_mut() {
            terminal.set_render_options(render);
            terminal.set_default_colors(defaults);
            terminal.set_colors(colors);
            if sync_focus {
                terminal.report_focus(focused);
            }
            if terminal.poll() {
                changed = true;
                self.terms.term.dirty = true;
                output = true;
            }
            for text in terminal.take_clipboard() {
                // A program asked to copy (OSC 52): it may fill the clipboard, never read it.
                if allow_osc52 && self.host.clipboard.set_text(&text) {
                    self.status = StatusMessage::success(lumen_i18n::tr_args(
                        "a11y_i18n.plural.state.msg.copied_arg0_characters_from_the_terminal",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(text.chars().count()))),
                        )],
                    ));
                }
            }
            bells = bells.saturating_add(terminal.take_bells());
        }
        if bells > 0 {
            self.terms.term.bell_flash = Some(Instant::now());
            self.terms.term.bell_serial = self.terms.term.bell_serial.wrapping_add(1);
            changed = true;
            self.terms.term.dirty = true;
            self.announce_terminal_bell(focused);
        }
        if changed {
            self.refresh_search_on_output();
        }
        changed |= self.poll_terminal_cwd(output);
        changed |= self.terminal_autoscroll_tick();
        let now = now_secs();
        let quiet = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|terminal| terminal.quiet_for() >= Duration::from_secs(1));
        if self.terms.term.dirty && quiet && now.saturating_sub(self.terms.term.last_save) >= 5 {
            self.persist_terminal_snapshot(rows, cols, now);
        }
        changed
    }
}
