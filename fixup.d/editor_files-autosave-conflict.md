# Autosave of a foreground buffer must respect a kept conflict

File: `crates/lumen-state/src/settings/general_prefs.rs` (SettingsA), fn `autosave_tick`.

Change: after the `let Some(editor) = self.editor.as_ref().filter(|editor| editor.dirty) else {..};`
line add `if editor.conflict { self.settings_ui.general.autosave_seen = None; return false; }`,
and key the rest timer on a content hash instead of `(editor.text.len(), editor.cursor)`
(`autosave_seen: Option<((usize, usize), Instant)>` -> `Option<(u64, Instant)>`).

Reason: audit ED-06/ED-07. After the user picks "Keep my edits" on the external-change banner
the buffer keeps `conflict == true`, but autosave still calls `save_editor(false)` on every rest
and re-raises the banner; a same-length replacement edit with the caret in place does not reset
the delay. The EditorFiles side (no re-prompt from the disk poll) is already done.
