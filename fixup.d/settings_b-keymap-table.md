# SettingsB — keymap table defaults (Fixup-owned keymap/table.rs)

File: `crates/lumen-state/src/keymap/table.rs` (Fixup-owned).
- NAV-13 / SC: `bindable("settings.search", "Search Settings", Settings, &[], &[])` (~line 875)
  should default to `Mod+F`: `&["Mod+F"], &["Mod+F"]` (reference
  `definitions-core-3.ts:235-239`). Keep `Scope::Settings`.
- SC-01: duplicate `workspace.delete` registration was already removed on this branch; no change
  needed (verified only one `bindable("workspace.delete", "Delete worktree", ...)` at line 806).
