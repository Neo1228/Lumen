# SettingsB — Shortcuts file action methods (Fixup-owned keymap/actions.rs)

File: `crates/lumen-state/src/keymap/actions.rs` (Fixup-owned). Audit SC-03 asks for file actions
(Edit file in Lumen, Open in VS Code, Open in Cursor, Open with default app, Reveal in file manager,
Reload from disk) in the Shortcuts heading. SettingsB has implemented the menu shell and existing
Reload/Export/Reset actions; add State methods `open_shortcut_file_in_editor(&mut self, editor: &str)`,
`reveal_shortcut_file(&mut self)` and `open_shortcut_file_with_default_app(&mut self)` using
`self.shortcuts_file()` and `crate::os` helpers if desired. Not blocking current build.
