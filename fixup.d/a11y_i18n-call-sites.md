# A11yI18n: call-site changes outside the A11yI18n globs

The framework side is in. `lumen_ui::AccessInfo` gained `with_selected`, `with_current`, `with_menu_popup`,
`with_listbox_popup`, `with_dialog_popup`, `with_invalid`, `with_required`; the AccessKit mapping now treats a
`role=button` with `checked` AND `expanded`/`current`/`selected` as NOT a toggle, and maps `checked` on a
`listitem` to `selected`. Scrims (keys ending `.scrim`) are unnamed generic containers without a click action.
Apply at the call sites (each is a one-line `.access(AccessInfo::default().with_…())` or a rename):

1. G2-01/G5-01/G6-07 rail + tabs: `shell/rail.rs` `rail.*` buttons -> `with_current(active)`; `inspector/source_control.rs:89-95`
   `inspector.tab.*` -> role `tab` (+ tablist parent) or `with_selected(active)`; `shell/dialogs_new.rs` `newws.tab.*` -> role `tab`, `focusable`.
2. G2-02/G6-05 disclosures: `chat/messages.rs:476` `thread.thought.*`/`thread.tools.*`, `scm.section.*`, `newws.advanced`,
   `pr.file.#.toggle`: replace `checked` with `.access(AccessInfo::default().with_expanded(open))`.
3. G2-03/G6-13 popups: composer `ctrl.mode/model/effort` (`composer_chrome.rs:215-245`) `.with_listbox_popup().with_expanded(open)`,
   `ctrl.attach`, `tab.new`, `rail.more`, `scm.overflow` `.with_menu_popup()`.
4. G6-06 `chat/code_block.rs:260` `code.copy.*`: drop `checked`. G5-15 `rail.reveal`: drop `checked`.
5. G5-02 `shell/rail.rs:481` `session.N`: role `option` inside a `listbox` "Sessions" (listitem+checked now maps to selected).
6. G6-01..04 keyboard reach: `automations.rs:392`, `skills.rs:279`, `shell/board.rs:47`, `inspector/diff.rs:402`: add `.focusable(true)`; `history.rs:155`/`skills.rs:123` search: real text input.
7. G6-10 `forge_pr_files.rs:606`: `tr_args("forge.pr.files.expand", &[("path", …)])`. G6-11 `settings/general.rs:436,442`: `tr("settings.zoom_out")`/`zoom_in`.
   G6-12 `settings/rows.rs:622-630`: `.label(tr(&title))`. G6-09 steppers: label "Decrease/Increase {setting}".
8. G6-08 row actions: `"{action}: {title}"` labels via `tr_args`. G6-14 `slash_popup.rs:86-87,200,228-230`: catalog ids.
9. G8-02 `crates/lumen-state/src/settings/prefs.rs:624`: default `lang: Lang::System` (system detection now probes macOS `AppleLanguages`).
10. G8-05 `source_control_history.rs:468`: commit-detail time is UTC 24h; convert to local + `clock_text` (needs a local-offset helper in `os.rs`).
11. G9/G10 string families (menus, shortcuts, session menu, page headers, SCM section titles, inbox chips, cleanup ages, compact ages,
    provider headers, goal elapsed, `/agents` summary, automation time `format_clock`, `short_time_ago`, `format_tokens`/currency, durations):
    not covered by A11yI18n globs; need catalog ids by their owners. `time.weeks_ago` style helpers now exist in `i18n::relative_time`.
12. G4-01/02: `os.rs` poll loop should read Reduce Motion / Increase Contrast / Reduce Transparency together (os.rs not in A11yI18n globs).
13. G7-01 `ime_cursor_area`: hard-coded picker geometry needs the scene rect of the query field; `AppSpec::ime_cursor_area` has no scene access
    (signature change in `framework`/`app` owner files).
