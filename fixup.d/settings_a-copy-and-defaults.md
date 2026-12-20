  File: crates/lumen-state/src/settings/nav.rs (BASE_SETTINGS_ENTRIES)
  Change: rename the search titles "Colour theme" -> "Color theme", "Import colour scheme" -> "Import color scheme", "Colour-scheme file path" -> "Color-scheme file path" (SettingsA renamed the rows through settings_a.* messages; the search result title is looked up by English text, so it still shows the old spelling).
  Why: GEN-17 (US spelling) must match between the row and its search result.

  File: crates/lumen-state/src/settings/prefs.rs
  Change: (1) `Prefs::load`: tolerate one bad field the way `PanePrefs::from_json_keeping_valid_fields` does in pane_prefs.rs (DEF-10). (2) defaults: markdown_default_view Preview (DEF-01), terminal scrollback default 5000 with choices 5k/10k/25k/50k and clamp 1000..50000 (DEF-02), notify_terminal_bell false (DEF-03), TERMINAL_FONT_DEFAULT 14 (DEF-04).
  Why: Settings audit rows DEF-01..05, DEF-10; these live in the shared Prefs struct.

  File: crates/lumen-state/src/keymap/mod.rs
  Change: make ZOOM_MIN / ZOOM_MAX `pub` and re-export so the Appearance zoom row can use them (it duplicates 0.5 and 3.0 in view/settings/general.rs today).
  Why: single source of truth for the zoom limits (DEF-09).
