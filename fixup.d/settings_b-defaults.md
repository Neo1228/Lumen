# SettingsB — prefs.rs default changes (Fixup-owned file)

File: `crates/lumen-state/src/settings/prefs.rs` (Fixup-owned). Apply these exact default changes
from AuditSettingsAll62 rows DEF-01..DEF-05 and PDEF-11 note. Keep `pane_prefs.rs` permission
default `AgentPermission::Ask` unchanged: intentional safety deviation (PDEF-01).

- DEF-03: in `impl Default for Prefs` (`prefs.rs:630`) `notify_terminal_bell: true` -> `notify_terminal_bell: false`.
- DEF-04: `TERMINAL_FONT_DEFAULT` (`prefs.rs:24`) `12.5` -> `14.0`.
- DEF-05: `TERMINAL_LINE_HEIGHT_DEFAULT` (`prefs.rs:29`) `1.52` -> `1.0` (stored as multiplier; the pane shows the multiplier, not pixels).
- DEF-02: `TERMINAL_SCROLLBACK_CHOICES` (`prefs.rs:122`) `[2_000, 10_000, 50_000]` -> `[5_000, 10_000, 25_000, 50_000]`; `TERMINAL_SCROLLBACK_MIN` `100` -> `1_000`; `TERMINAL_SCROLLBACK_MAX` `200_000` -> `50_000`; in `Prefs::default` (`prefs.rs:647`) `terminal_scrollback: 10_000` -> `5_000`.
- DEF-01: in `Prefs::default` (`prefs.rs:679`) `markdown_default_view: MarkdownDefaultView::Source` -> `MarkdownDefaultView::Preview`; also move `#[default]` on the enum (`prefs.rs:306-311`) from `Source` to `Preview` so serde default matches.
- DEF-07: leave `agent_status_hooks: false` + consent flag: consent is intentional; document as safety deviation.
- DEF-08 (optional follow-up; needs defaults to match reference): add terminal cursor fields with defaults `terminal_cursor_style: "block"`, `terminal_cursor_blink: true`, `terminal_cursor_opacity: 1.0`, terminal pane opacity `0.9`, divider thickness `3`, padding `4`, line-height multiplier default `1.0`.
- Tests that pin the old values inside `prefs.rs` (`prefs.rs:1573-1576`: `terminal_font_size() == 12.5`, `terminal_scrollback() == 10_000`) must be updated to `14.0` and `5_000`.

No other file changed by SettingsB needs this.
