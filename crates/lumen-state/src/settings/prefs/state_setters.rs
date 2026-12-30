//! State actions that change one preference.

use crate::persist::SharedSettings;
use super::*;

impl State {
    pub(crate) fn save_prefs(&mut self) {
        if let Err(err) = self.app.settings_ui.prefs.save(&self.host.data_dir) {
            self.status = StatusMessage::error(lumen_i18n::text_args(
                self.lang(),
                "state.prefs.save_failed",
                &[("err", Arg::Str(&err))],
            ));
        }
    }

    pub fn set_suppress_when_focused(&mut self, on: bool) {
        self.app.settings_ui.prefs.suppress_when_focused = on;
        self.save_prefs();
    }

    pub fn set_auto_save_delay_ms(&mut self, ms: u32) {
        self.app.settings_ui.prefs.auto_save_delay_ms =
            ms.clamp(AUTO_SAVE_DELAY_MIN, AUTO_SAVE_DELAY_MAX);
        self.app.settings_ui.general.autosave_seen = None;
        self.save_prefs();
    }

    pub fn step_auto_save_delay_ms(&mut self, delta: i32) {
        let current = i64::from(self.app.settings_ui.prefs.auto_save_delay_ms());
        let next = current + i64::from(delta) * i64::from(AUTO_SAVE_DELAY_STEP);
        self.set_auto_save_delay_ms(u32::try_from(next.clamp(0, i64::from(u32::MAX))).unwrap_or(0));
    }

    pub fn set_editor_font_family(&mut self, family: TerminalFontFamily) {
        self.app.settings_ui.prefs.editor_font_family = family;
        self.save_prefs();
    }

    pub fn set_editor_font_weight(&mut self, weight: u16) {
        self.app.settings_ui.prefs.editor_font_weight =
            weight.clamp(EDITOR_WEIGHT_MIN, EDITOR_WEIGHT_MAX);
        self.save_prefs();
    }

    pub fn step_editor_font_weight(&mut self, delta: i16) {
        let current = i32::from(self.app.settings_ui.prefs.editor_font_weight());
        let next = current + i32::from(delta) * 100;
        self.set_editor_font_weight(u16::try_from(next.clamp(100, 900)).unwrap_or(400));
    }

    pub fn set_editor_line_height(&mut self, value: f32) {
        let value = if value.is_finite() {
            if value <= 0.0 {
                0.0
            } else if value >= 8.0 {
                value.clamp(8.0, 72.0)
            } else {
                value.clamp(EDITOR_LINE_HEIGHT_MIN, EDITOR_LINE_HEIGHT_MAX)
            }
        } else {
            0.0
        };
        self.app.settings_ui.prefs.editor_line_height = value;
        self.save_prefs();
    }

    pub fn step_editor_line_height(&mut self, delta: f32) {
        let current = self.app.settings_ui.prefs.editor_line_height;
        let next = if current <= 0.0 {
            if delta > 0.0 { 1.0 } else { 0.0 }
        } else if current >= 8.0 {
            current + delta * 2.0
        } else {
            current + delta * 0.1
        };
        if next < EDITOR_LINE_HEIGHT_MIN && next > 0.0 {
            self.set_editor_line_height(0.0);
        } else {
            self.set_editor_line_height(next);
        }
    }

    pub fn set_editor_ligatures(&mut self, mode: EditorLigatures) {
        self.app.settings_ui.prefs.editor_ligatures = mode;
        self.save_prefs();
    }

    pub fn set_editor_end_of_line(&mut self, mode: EditorEndOfLine) {
        self.app.settings_ui.prefs.editor_end_of_line = mode;
        self.save_prefs();
    }

    pub fn set_diff_default_view(&mut self, view: DiffDefaultView) {
        self.app.settings_ui.prefs.diff_default_view = view;
        self.save_prefs();
    }

    pub fn set_diff_wrap_lines(&mut self, on: bool) {
        self.app.settings_ui.prefs.diff_wrap_lines = on;
        self.save_prefs();
    }

    pub fn set_diff_collapse_unchanged(&mut self, on: bool) {
        self.app.settings_ui.prefs.diff_collapse_unchanged = on;
        self.save_prefs();
    }

    pub fn set_diff_authorship(&mut self, on: bool) {
        self.app.settings_ui.prefs.diff_authorship = on;
        self.save_prefs();
        self.reload_diff();
    }

    pub fn set_markdown_default_view(&mut self, view: MarkdownDefaultView) {
        self.app.settings_ui.prefs.markdown_default_view = view;
        self.save_prefs();
    }

    pub fn set_terminal_follows_app_theme(&mut self, on: bool) {
        self.app.settings_ui.prefs.terminal_follows_app_theme = on;
        self.apply_terminal_preferences();
        self.save_prefs();
    }

    pub fn set_density(&mut self, density: Density) {
        self.app.settings_ui.prefs.density = density;
        self.save_prefs();
        let value = match density {
            Density::Comfortable => {
                lumen_i18n::text(self.lang(), "state.prefs.density.comfortable")
            }
            Density::Compact => lumen_i18n::text(self.lang(), "state.prefs.density.compact"),
        };
        self.status = StatusMessage::info(lumen_i18n::text_args(
            self.lang(),
            "state.prefs.density",
            &[("value", Arg::Str(&value))],
        ));
    }

    /// Row height of the code viewer and editor for the current font size and line-height pref.
    #[must_use]
    pub fn editor_row_height(&self) -> f32 {
        let prefs = self.app.settings_ui.prefs();
        prefs.editor_row_height(prefs.editor_font_size())
    }

    pub fn set_editor_font_size(&mut self, size: f32) {
        let size = (size.clamp(EDITOR_FONT_MIN, EDITOR_FONT_MAX) * 2.0).round() / 2.0;
        self.app.settings_ui.prefs.editor_font_size = size;
        // Row wrap depends on the text width, so the cached row index and marks are rebuilt.
        self.code.tools.metrics =
            std::cell::RefCell::new(lumen_editor::metrics::EditorMetrics::default());
        self.save_prefs();
        let size_text = format!("{size}");
        self.status = StatusMessage::info(lumen_i18n::text_args(
            self.lang(),
            "state.prefs.editor_font",
            &[("size", Arg::Str(&size_text))],
        ));
    }

    pub fn step_editor_font_size(&mut self, delta: f32) {
        self.set_editor_font_size(
            self.app.settings_ui.prefs.editor_font_size() + delta * EDITOR_FONT_STEP,
        );
    }

    pub fn set_terminal_font_size(&mut self, size: f32) {
        let size = (size.clamp(TERMINAL_FONT_MIN, TERMINAL_FONT_MAX) * 2.0).round() / 2.0;
        self.app.settings_ui.prefs.terminal_font_size = size;
        self.save_prefs();
        let size_text = format!("{size}");
        self.status = StatusMessage::info(lumen_i18n::text_args(
            self.lang(),
            "state.prefs.terminal_font",
            &[("size", Arg::Str(&size_text))],
        ));
    }

    pub fn step_terminal_font_size(&mut self, delta: f32) {
        self.set_terminal_font_size(
            self.app.settings_ui.prefs.terminal_font_size() + delta * TERMINAL_FONT_STEP,
        );
    }

    pub fn set_terminal_font_family(&mut self, family: TerminalFontFamily) {
        self.app.settings_ui.prefs.terminal_font_family = family;
        self.save_prefs();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.terminal_font_arg0",
            &[("arg0", Arg::Str(&lumen_i18n::display_arg(&family.label())))],
        ));
    }

    pub fn set_terminal_line_height(&mut self, height: f32) {
        let height = if height.is_finite() {
            height.clamp(TERMINAL_LINE_HEIGHT_MIN, TERMINAL_LINE_HEIGHT_MAX)
        } else {
            TERMINAL_LINE_HEIGHT_DEFAULT
        };
        let height = (height * 100.0).round() / 100.0;
        self.app.settings_ui.prefs.terminal_line_height = height;
        self.save_prefs();
        let px = self.app.settings_ui.prefs().terminal_row_height();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.terminal_line_height_px_px",
            &[("px", Arg::Str(&format!("{px:.0}")))],
        ));
    }

    pub fn step_terminal_line_height(&mut self, delta: f32) {
        self.set_terminal_line_height(
            self.app.settings_ui.prefs.terminal_line_height() + delta * TERMINAL_LINE_HEIGHT_STEP,
        );
    }

    pub fn set_editor_minimap(&mut self, on: bool) {
        self.app.settings_ui.prefs.editor_minimap = on;
        self.save_prefs();
    }

    pub fn set_editor_inline_blame(&mut self, on: bool) {
        self.app.settings_ui.prefs.editor_inline_blame = on;
        self.save_prefs();
    }

    pub fn set_word_wrap(&mut self, on: bool) {
        self.app.settings_ui.prefs.word_wrap = on;
        self.code.tools.metrics =
            std::cell::RefCell::new(lumen_editor::metrics::EditorMetrics::default());
        self.save_prefs();
        let id = if on {
            "state.prefs.word_wrap_on"
        } else {
            "state.prefs.word_wrap_off"
        };
        self.status = StatusMessage::info(lumen_i18n::text(self.lang(), id));
    }

    pub fn set_terminal_scrollback(&mut self, rows: u32) {
        let rows = rows.clamp(TERMINAL_SCROLLBACK_MIN, TERMINAL_SCROLLBACK_MAX);
        self.app.settings_ui.prefs.terminal_scrollback = rows;
        self.settings_set_text(SettingsField::TerminalScrollback, &rows.to_string());
        self.apply_terminal_preferences();
        self.save_prefs();
        self.status = StatusMessage::info(lumen_i18n::text_args(
            self.lang(),
            "a11y_i18n.plural.state.prefs.scrollback",
            &[("n", Arg::Usize(usize::try_from(rows).unwrap_or(0)))],
        ));
    }

    /// Whether the Scrollback rows control shows the custom field: the Custom segment was chosen,
    /// or the stored row count matches none of the presets (an edited file, an older build).
    #[must_use]
    pub fn terminal_scrollback_is_custom(&self) -> bool {
        self.pane_prefs().terminal_scrollback_custom
            || !TERMINAL_SCROLLBACK_CHOICES
                .contains(&self.app.settings_ui.prefs.terminal_scrollback())
    }

    /// Switch the Scrollback rows control between the preset segments and the custom field.
    pub fn set_terminal_scrollback_custom(&mut self, custom: bool) {
        self.edit_pane_prefs(|p| p.terminal_scrollback_custom = custom);
        if custom {
            let rows = self.app.settings_ui.prefs.terminal_scrollback();
            self.settings_set_text(SettingsField::TerminalScrollback, &rows.to_string());
            self.settings_focus_field(SettingsField::TerminalScrollback);
        } else {
            self.settings_blur();
        }
    }

    /// Apply the custom scrollback field, reverting the text when it is not a number.
    pub(crate) fn commit_terminal_scrollback_field(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(SettingsField::TerminalScrollback)
            .trim()
            .to_owned();
        if let Ok(rows) = text.parse::<u32>() {
            self.set_terminal_scrollback(rows);
        } else {
            let current = self.app.settings_ui.prefs.terminal_scrollback();
            self.settings_set_text(SettingsField::TerminalScrollback, &current.to_string());
        }
    }

    /// Use bundled colour scheme `id` for terminals; an empty or unknown id returns to the
    /// named palette.
    pub fn set_terminal_scheme(&mut self, id: &str) {
        let known = lumen_terminal::terminal::theme_library::find(id);
        self.app.settings_ui.prefs.terminal_scheme =
            known.map(|scheme| scheme.id.to_owned()).unwrap_or_default();
        self.apply_terminal_preferences();
        self.save_prefs();
        self.status = match known {
            Some(scheme) => StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.terminal_scheme_arg0",
                &[("arg0", Arg::Str(&lumen_i18n::display_arg(&scheme.label)))],
            )),
            None => StatusMessage::info(lumen_i18n::tr("state.msg.terminal_scheme_default")),
        };
    }

    /// The bundled scheme in use, if one is chosen.
    #[must_use]
    pub fn terminal_scheme(
        &self,
    ) -> Option<&'static lumen_terminal::terminal::theme_library::BundledScheme> {
        lumen_terminal::terminal::theme_library::find(&self.app.settings_ui.prefs.terminal_scheme)
    }

    pub fn set_terminal_palette(&mut self, palette: TerminalPalette) {
        self.app.settings_ui.prefs.terminal_scheme.clear();
        self.app.settings_ui.prefs.terminal_palette = palette;
        // A palette picked by hand wins over the light/dark pairing.
        self.app.settings_ui.prefs.terminal_follows_app_theme = false;
        self.apply_terminal_preferences();
        self.save_prefs();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.terminal_palette_arg0",
            &[("arg0", Arg::Str(&lumen_i18n::display_arg(&palette.label())))],
        ));
    }

    /// Applies to shells started from now on.
    pub fn set_terminal_shell_integration(&mut self, on: bool) {
        self.app.settings_ui.prefs.terminal_shell_integration = on;
        self.save_prefs();
    }

    pub fn set_terminal_copy_on_select(&mut self, on: bool) {
        self.app.settings_ui.prefs.terminal_copy_on_select = on;
        self.save_prefs();
        let id = if on {
            "state.prefs.copy_on_select_on"
        } else {
            "state.prefs.copy_on_select_off"
        };
        self.status = StatusMessage::info(lumen_i18n::text(self.lang(), id));
    }

    /// SetPanesC43: record the telemetry opt-in choice (off by default; nothing is sent).
    pub fn set_telemetry_opt_in(&mut self, on: bool) {
        self.save_prefs();
        self.set_telemetry_choice(on);
        self.status = StatusMessage::info(lumen_i18n::tr(if on {
            "state.msg.telemetry_opted_in_saved"
        } else {
            "state.msg.telemetry_opted_out_saved"
        }));
    }

    /// The master switch for notification sounds.
    pub fn set_notify_sound(&mut self, on: bool) {
        self.app.settings_ui.prefs.notify_sound = on;
        self.save_prefs();
    }

    /// Set the sound of finished turns, errors and background jobs.
    pub fn set_turn_notify_sound(&mut self, sound: NotifySound) {
        self.app.settings_ui.prefs.sound_turn = sound;
        self.save_prefs();
    }

    /// Set the sound of agent tasks.
    pub fn set_agent_notify_sound(&mut self, sound: NotifySound) {
        self.app.settings_ui.prefs.sound_agent = sound;
        self.save_prefs();
    }

    pub fn set_notification_volume(&mut self, value: u8) {
        self.app.settings_ui.prefs.notification_volume = value.min(100);
        self.save_prefs();
    }

    pub fn set_notification_custom_file(&mut self, path: &str) {
        self.app.settings_ui.prefs.notification_custom_file = path.trim().to_owned();
        self.save_prefs();
    }

    /// In-app reduced-motion preference.
    pub fn set_reduce_motion(&mut self, mode: ReduceMotion) {
        self.app.settings_ui.prefs.reduce_motion = mode;
        self.save_prefs();
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.motion_arg0",
            &[("arg0", Arg::Str(&lumen_i18n::display_arg(&mode.label())))],
        ));
    }

    /// Whether motion should be reduced right now: the in-app setting, or the OS setting.
    #[must_use]
    pub fn reduce_motion_effective(&self) -> bool {
        if self.pane_prefs().appearance_reduce_effects {
            return true;
        }
        match self.app.settings_ui.prefs.reduce_motion {
            ReduceMotion::Reduced => true,
            ReduceMotion::Full => false,
            ReduceMotion::System => self
                .app
                .settings_ui
                .os_reduce_motion
                .load(Ordering::Relaxed),
        }
    }

    /// Repaint when the OS accessibility poller changed a flag.
    pub(crate) fn sync_os_accessibility(&mut self) -> bool {
        let reduced = self
            .app
            .settings_ui
            .os_reduce_motion
            .load(Ordering::Relaxed);
        let contrast = self
            .app
            .settings_ui
            .os_high_contrast
            .load(Ordering::Relaxed);
        let reduced_changed =
            self.app.settings_ui.os_reduce_motion_seen.replace(reduced) != reduced;
        let contrast_changed =
            self.app.settings_ui.os_high_contrast_seen.replace(contrast) != contrast;
        let solid = self
            .app
            .settings_ui
            .os_reduce_transparency
            .load(Ordering::Relaxed);
        let solid_changed = self
            .app
            .settings_ui
            .os_reduce_transparency_seen
            .replace(solid)
            != solid;
        reduced_changed || contrast_changed || solid_changed
    }

    /// Test hook: set the cached OS Reduce Motion flag.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_os_reduce_motion(&mut self, reduced: bool) {
        self.app
            .settings_ui
            .os_reduce_motion
            .store(reduced, Ordering::Relaxed);
        self.app.settings_ui.os_reduce_motion_seen.set(reduced);
    }

    /// Whether window chrome may be drawn translucent over the blurred desktop.
    #[must_use]
    pub fn window_chrome_translucent(&self) -> bool {
        crate::os::chrome_translucent(
            self.window_glass_active(),
            self.pane_prefs().appearance_reduce_effects,
            self.app
                .settings_ui
                .os_reduce_transparency
                .load(Ordering::Relaxed),
        )
    }

    /// Whether the host reports its High Contrast accessibility setting.
    #[must_use]
    pub fn system_high_contrast(&self) -> bool {
        self.app
            .settings_ui
            .os_high_contrast
            .load(Ordering::Relaxed)
    }

    /// Test hook: set the cached OS High Contrast flag.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_os_high_contrast(&mut self, enabled: bool) {
        self.app
            .settings_ui
            .os_high_contrast
            .store(enabled, Ordering::Relaxed);
        self.app.settings_ui.os_high_contrast_seen.set(enabled);
    }

    /// The concrete interface language every view and status message uses.
    pub fn lang(&self) -> crate::Language {
        self.app.settings_ui.prefs.lang.resolve()
    }

    pub fn set_language(&mut self, lang: Lang) {
        self.app.settings_ui.prefs.lang = lang;
        lumen_i18n::set_current(lang.resolve());
        self.relocalize_status();
        self.save_prefs();
    }

    /// Re-render a standing `Ready` or `Indexing` line in the current language; a one-off
    /// message keeps the language it was written in.
    pub(crate) fn relocalize_status(&mut self) {
        match self.status.kind() {
            crate::StatusKind::Ready => self.status = StatusMessage::ready(),
            crate::StatusKind::Indexing => self.status = StatusMessage::indexing(),
            _ => {}
        }
    }

    pub fn set_notify_event(&mut self, event: NotifyEvent, on: bool) {
        match event {
            NotifyEvent::TurnComplete => self.app.settings_ui.prefs.notify_turn = on,
            NotifyEvent::AgentComplete => self.app.settings_ui.prefs.notify_agent = on,
            NotifyEvent::ApprovalNeeded => self.app.settings_ui.prefs.notify_approval = on,
            NotifyEvent::Error => self.app.settings_ui.prefs.notify_error = on,
            NotifyEvent::BackgroundJob => self.app.settings_ui.prefs.notify_job = on,
            NotifyEvent::TerminalBell => self.app.settings_ui.prefs.notify_terminal_bell = on,
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.arg0_notifications_arg1",
            &[
                ("arg0", Arg::Str(&lumen_i18n::display_arg(&event.label()))),
                (
                    "arg1",
                    Arg::Str(&lumen_i18n::display_arg(&if on {
                        lumen_i18n::tr("state.msg.on")
                    } else {
                        lumen_i18n::tr("state.msg.off")
                    })),
                ),
            ],
        ));
        self.save_prefs();
    }

    pub fn set_notify_approval(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::ApprovalNeeded, on);
    }

    pub fn set_notify_terminal_bell(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::TerminalBell, on);
    }

    pub fn set_voice_vocabulary(&mut self, text: &str) {
        self.app.settings_ui.prefs.voice_vocabulary = text.trim().to_owned();
        self.save_prefs();
    }

    pub fn set_notify_hidden_workspaces(&mut self, on: bool) {
        self.app.settings_ui.prefs.notify_hidden_workspaces = on;
        self.save_prefs();
    }

    pub fn set_dock_unread(&mut self, on: bool) {
        self.app.settings_ui.prefs.dock_unread = on;
        self.save_prefs();
    }

    pub fn set_perf_disk_notice(&mut self, on: bool) {
        self.app.settings_ui.prefs.perf_disk_notice = on;
        self.save_prefs();
    }

    pub fn set_perf_tabs_notice(&mut self, on: bool) {
        self.app.settings_ui.prefs.perf_tabs_notice = on;
        self.save_prefs();
    }

    pub fn set_perf_history_notice(&mut self, on: bool) {
        self.app.settings_ui.prefs.perf_history_notice = on;
        self.save_prefs();
    }

    /// Manual do-not-disturb: silences desktop banners and sound, keeps the inbox.
    pub fn set_dnd(&mut self, on: bool) {
        self.app.settings_ui.prefs.dnd = on;
        self.status = StatusMessage::info(if on {
            lumen_i18n::tr("state.msg.do_not_disturb_on")
        } else {
            lumen_i18n::tr("state.msg.do_not_disturb_off")
        });
        self.save_prefs();
    }

    pub fn set_quiet_hours(&mut self, on: bool) {
        self.app.settings_ui.prefs.quiet_hours = on;
        self.status = StatusMessage::info(if on {
            lumen_i18n::tr("state.msg.quiet_hours_on")
        } else {
            lumen_i18n::tr("state.msg.quiet_hours_off")
        });
        self.save_prefs();
    }

    /// Set both quiet-hours edges, in minutes since local midnight.
    pub fn set_quiet_hours_range(&mut self, start: u16, end: u16) {
        self.app.settings_ui.prefs.quiet_start = start % 1440;
        self.app.settings_ui.prefs.quiet_end = end % 1440;
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.quiet_hours_arg0_to_arg1",
            &[
                (
                    "arg0",
                    Arg::Str(&lumen_i18n::display_arg(
                        &crate::notify::format_minutes_of_day(
                            self.app.settings_ui.prefs.quiet_start,
                        ),
                    )),
                ),
                (
                    "arg1",
                    Arg::Str(&lumen_i18n::display_arg(
                        &crate::notify::format_minutes_of_day(self.app.settings_ui.prefs.quiet_end),
                    )),
                ),
            ],
        ));
        self.save_prefs();
    }

    /// Move one quiet-hours edge by `delta_minutes`, wrapping around midnight.
    pub fn adjust_quiet_start(&mut self, delta_minutes: i32) {
        let start = self.app.settings_ui.prefs.quiet_start;
        let end = self.app.settings_ui.prefs.quiet_end;
        self.set_quiet_hours_range(Self::wrap_day(start, delta_minutes), end);
    }

    pub fn adjust_quiet_end(&mut self, delta_minutes: i32) {
        let start = self.app.settings_ui.prefs.quiet_start;
        let end = self.app.settings_ui.prefs.quiet_end;
        self.set_quiet_hours_range(start, Self::wrap_day(end, delta_minutes));
    }

    pub fn set_notify_agent(&mut self, on: bool) {
        self.set_notify_event(NotifyEvent::AgentComplete, on);
    }

    pub(super) fn wrap_day(minutes: u16, delta: i32) -> u16 {
        (i32::from(minutes) + delta).rem_euclid(1440) as u16
    }

    /// Default indent width for files that show none: 0 (language default), 2, 4 or 8.
    pub fn set_indent_width(&mut self, width: u8) {
        if !matches!(width, 0 | 2 | 4 | 8) {
            return;
        }
        self.app.settings_ui.prefs.indent_width = width;
        self.save_prefs();
        self.status = StatusMessage::info(if width == 0 {
            lumen_i18n::text(self.lang(), "state.prefs.indent_auto")
        } else {
            lumen_i18n::text_args(
                self.lang(),
                "a11y_i18n.plural.state.prefs.indent_width",
                &[("n", Arg::Usize(usize::from(width)))],
            )
        });
    }

    /// Set the terminal shell; blank restores the account's shell. A path that is not a file is
    /// refused so the next terminal never fails to start.
    pub fn set_terminal_shell(&mut self, shell: &str) {
        let shell = shell.trim();
        if !shell.is_empty() && !Path::new(shell).is_file() {
            self.status = StatusMessage::error(lumen_i18n::text_args(
                self.lang(),
                "state.prefs.shell_missing",
                &[("shell", Arg::Str(shell))],
            ));
            return;
        }
        self.app.settings_ui.prefs.terminal_shell = shell.to_owned();
        if !shell.is_empty() {
            self.set_terminal_shell_mode(true);
        }
        self.save_prefs();
        self.status = StatusMessage::info(if shell.is_empty() {
            lumen_i18n::text(self.lang(), "state.prefs.shell_default")
        } else {
            lumen_i18n::text_args(
                self.lang(),
                "state.prefs.shell_custom",
                &[("shell", Arg::Str(shell))],
            )
        });
    }

    /// The custom shell program, or empty when the system shell is used.
    pub(super) fn custom_shell(&self) -> &str {
        if self.pane_prefs().terminal_shell_mode == "custom" {
            self.app.settings_ui.prefs.terminal_shell.trim()
        } else {
            ""
        }
    }

    /// The command language of the shell that new terminals start.
    pub(crate) fn terminal_dialect(&self) -> lumen_editor::debug::shell_line::Dialect {
        let plugin = self
            .ext
            .plugin_host
            .terminal_override
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(|shell| shell.program.clone());
        let program = plugin.unwrap_or_else(|| match self.custom_shell() {
            "" => lumen_terminal::terminal::shell::default_shell().program,
            custom => custom.to_owned(),
        });
        lumen_editor::debug::shell_line::Dialect::of(&program)
    }

    /// Start a terminal session in the workspace with the preferred shell (the account's when
    /// none is set).
    pub(crate) fn spawn_configured_shell(
        &self,
        rows: u16,
        cols: u16,
    ) -> Result<TerminalSession, String> {
        let config = self.app.settings_ui.prefs.terminal_config();
        let custom = self.custom_shell();
        let pane_key = self.terminal_pane_key();
        let mut hook_env = self.fleet.agent_status.hook_env(&pane_key);
        let plugin_shell = self
            .ext
            .plugin_host
            .terminal_override
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(shell) = &plugin_shell {
            hook_env.extend(shell.env.iter().cloned());
        }
        let cwd = plugin_shell
            .as_ref()
            .and_then(|shell| shell.cwd.as_deref())
            .unwrap_or(&self.ws.cwd);
        if self.pane_prefs().terminal_save_history {
            hook_env.extend(workspace_history_env(&self.host.data_dir, cwd));
        }
        hook_env.extend(lumen_workspace::worktree_env::env_for(
            &self.host.data_dir,
            cwd,
        ));
        if self.app.settings_ui.prefs.terminal_shell_integration {
            let scripts = self.host.data_dir.join("shell-integration");
            hook_env.push((
                lumen_terminal::terminal::SHELL_INTEGRATION_ENV.to_owned(),
                scripts.to_string_lossy().into_owned(),
            ));
        }
        let env: Vec<(&str, &str)> = hook_env
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        if let Some(program) = plugin_shell
            .as_ref()
            .and_then(|shell| shell.program.as_deref())
        {
            let args: Vec<&str> = plugin_shell
                .as_ref()
                .map(|shell| shell.args.iter().map(String::as_str).collect())
                .unwrap_or_default();
            let run = Program {
                cwd,
                program,
                args: &args,
                env: &env,
                rows,
                cols,
            };
            return self.spawn_program_session(&run, false, config);
        }
        if custom.is_empty() {
            return self.spawn_shell_session(cwd, (rows, cols), &env, config);
        }
        let args: &[&str] = if cfg!(target_os = "macos") {
            &["-l"]
        } else {
            &[]
        };
        let run = Program {
            cwd,
            program: custom,
            args,
            env: &env,
            rows,
            cols,
        };
        self.spawn_program_session(&run, false, config)
    }

    /// Push the palette and history length onto running shells so a preference change shows
    /// immediately without restarting them.
    pub(crate) fn apply_terminal_preferences(&mut self) {
        let config = self.app.settings_ui.prefs.terminal_config();
        let colors = self.terminal_colors();
        let (predict, style) = self.terminal_prediction();
        let push = |session: &mut TerminalSession| {
            session.set_colors(colors);
            if let Some(rows) = config.scrollback {
                session.set_scrollback(rows);
            }
            session.set_prediction(predict, style);
        };
        if let Some(session) = self.terms.term.session.as_mut() {
            push(session);
        }
        for tab in &mut self.terms.term.tabs {
            if let Some(session) = tab.session.as_mut() {
                push(session);
            }
        }
        for pane in self.terms.term_panes.values_mut() {
            if let Some(session) = pane.session.as_mut() {
                push(session);
            }
            for tab in &mut pane.tabs {
                if let Some(session) = tab.session.as_mut() {
                    push(session);
                }
            }
        }
    }

    /// When and how remote terminals draw typed text before the host echoes it.
    pub(crate) fn terminal_prediction(
        &self,
    ) -> (
        lumen_terminal::terminal::PredictMode,
        lumen_terminal::terminal::PredictStyle,
    ) {
        let prefs = self.pane_prefs();
        (
            lumen_terminal::terminal::PredictMode::from_index(prefs.terminal_predict_remote),
            lumen_terminal::terminal::PredictStyle::from_index(prefs.terminal_predicted_style),
        )
    }
}
