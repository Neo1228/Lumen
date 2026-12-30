//! Background buffers: auto-save and external-change follow for the tabs that are not in front.
//!
//! The foreground buffer is handled by `autosave_tick` and `poll_editor_disk`. A tab that rests
//! in the strip keeps its own text, so it needs the same two checks or its edits would only live
//! until the next quit.

use std::time::{Duration, Instant};

use crate::State;
use crate::status::StatusMessage;

use lumen_editor::metrics::editor_plain_lines;

/// Smallest gap between two scans of the resting tabs.
const SCAN_EVERY: Duration = Duration::from_millis(1000);

/// What one resting buffer needs after a scan.
enum Step {
    Idle,
    /// The buffer changed; the caller should redraw.
    Changed,
}

impl State {
    /// Scan the resting tabs: save dirty ones after the auto-save delay and follow external disk
    /// changes (a clean tab reloads, a dirty tab is marked as conflicting and never auto-saved).
    pub(crate) fn poll_background_buffers(&mut self) -> bool {
        let now = self.store.clock.now();
        if self
            .code
            .tools
            .tabs
            .bg_scanned
            .is_some_and(|last| now.saturating_duration_since(last) < SCAN_EVERY)
        {
            return false;
        }
        self.code.tools.tabs.bg_scanned = Some(now);
        let auto_save = self.app.settings_ui.prefs.auto_save;
        let pause =
            Duration::from_millis(u64::from(self.app.settings_ui.prefs.auto_save_delay_ms()));
        let cwd = self.ws.cwd.clone();
        let mut changed = false;
        let mut notice: Option<StatusMessage> = None;
        for slot in &mut self.code.tools.tabs.slots {
            let Some(payload) = slot.payload.as_mut() else {
                continue;
            };
            let Some(editor) = payload.editor.as_mut() else {
                continue;
            };
            let step = if editor.dirty {
                if editor.conflict {
                    payload.autosave_seen = None;
                    Step::Idle
                } else if editor.changed_on_disk(&cwd) {
                    editor.conflict = true;
                    payload.autosave_seen = None;
                    notice = Some(StatusMessage::info(lumen_i18n::tr_args(
                        "state.msg.arg0_changed_on_disk_overwrite_or_reload",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&editor.path)),
                        )],
                    )));
                    Step::Changed
                } else if auto_save && !editor.never_saved() {
                    // Resting buffers cannot be edited in place while stashed; a new
                    // autosave timer is all that is needed, not a full-buffer hash.
                    let signature = 0_u64;
                    match payload.autosave_seen {
                        Some((seen, since)) if seen == signature => {
                            if now.saturating_duration_since(since) >= pause {
                                payload.autosave_seen = None;
                                match editor.save(&cwd) {
                                    Ok(()) => {
                                        payload.viewer.lines =
                                            std::sync::Arc::new(editor_plain_lines(&editor.text));
                                        payload.viewer.size = editor.text.len() as u64;
                                        Step::Changed
                                    }
                                    Err(err) => {
                                        // Not tried again until the user has decided.
                                        editor.conflict |= err == lumen_editor::editor::READ_ONLY
                                            || err
                                                .starts_with(lumen_editor::editor::NO_SAFETY_COPY);
                                        notice = Some(StatusMessage::error(lumen_i18n::tr_args(
                                            "state.msg.save_failed_err",
                                            &[(
                                                "err",
                                                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                                    &err,
                                                )),
                                            )],
                                        )));
                                        Step::Changed
                                    }
                                }
                            } else {
                                Step::Idle
                            }
                        }
                        _ => {
                            payload.autosave_seen = Some((signature, now));
                            Step::Idle
                        }
                    }
                } else {
                    Step::Idle
                }
            } else {
                payload.autosave_seen = None;
                if editor.changed_on_disk(&cwd)
                    && editor
                        .reload_with_limit(&cwd, Some(super::EDITOR_MAX_BYTES))
                        .is_ok()
                {
                    payload.viewer.lines = std::sync::Arc::new(editor_plain_lines(&editor.text));
                    payload.viewer.size = editor.text.len() as u64;
                    payload.viewer.rev = payload.viewer.rev.wrapping_add(1);
                    Step::Changed
                } else {
                    Step::Idle
                }
            };
            if matches!(step, Step::Changed) {
                changed = true;
            }
        }
        if let Some(notice) = notice {
            self.status = notice;
        }
        changed
    }
}

/// Last-change bookkeeping for one resting buffer.
pub(crate) type AutosaveSeen = Option<(u64, Instant)>;
