# SettingsB — Terminal pane group order and missing groups (SettingsA-owned view/settings/agent.rs)

File: `apps/lumen/src/view/settings/agent.rs` (SettingsA-owned). Current `terminal_rows` at
`:1424`, `terminal_reference_rows` at `:974`, `terminal_rows_existing` at `:1430`. Apply from
AuditSettingsAll62 TERM-01..TERM-16, keeping existing controls that already match:

1. Group order must be: Terminal shell → Windows → Terminal themes → Terminal panes → Terminal
   cursor → Rendering → Window → Terminal interaction → Manage sessions → Advanced.
2. Delete the duplicate shell row/group: remove `terminal_rows_existing`'s "Terminal appearance"
   group + "Shell — Account default / Apply" row (the first row "Terminal shell" in
   `terminal_reference_rows` stays). Delete the separate "Appearance" group (merge into Terminal
   themes / Terminal panes).
3. Typography rows to add: `Font weight`, `Bold font weight` (700 default), `Font ligatures`
   (Auto/On/Off) — search ids `terminal-typography-search`.
4. Terminal cursor group: `Cursor shape` (Bar / Block / Underline, default Block), `Blinking cursor`
   (default on), `Cursor opacity` 0–1 step 0.05.
5. Terminal panes group: `Inactive pane opacity` 0–1 step 0.05 default 0.9, `Divider thickness`
   1–32 px default 3.
6. Window group: `Background opacity` 0–1, `Window material` (restart note), `Horizontal padding`
   and `Vertical padding` 0–512 px default 4, `Hide mouse while typing` (default off), `Color
   overrides`.
7. Terminal themes: split into Dark theme / Light theme slots, `Match dark mode`, divider colours
   `#3f3f46` / `#d4d4d8`, imports `Import from YAML`, `Import from Warp`, `Import from Ghostty`,
   `Import from Kitty`, `Match Claude Code to terminal theme`.
8. Move Scrollback into Advanced, using the presets from
   `TERMINAL_SCROLLBACK_CHOICES` (Fixup change to 5k/10k/25k/50k) plus a Custom number input
   clamped 1 000–50 000 step 100. Delete the old Behaviour group's 3-segment Scrollback row.
9. Terminal interaction: scroll speed typed number inputs (normal 0.5–3 step 0.05 default 1.15;
   fast 1–10 step 0.5 default 5; TUI 1–10 step 1 default 1) and `Reset to default`; fix orphan copy
   period on Option-as-Alt.
10. Advanced: add `Word separators` text field (default `` ()[]{}',"` ``) + `Reset to default`;
    numeric steppers as typed number fields.
11. Manage sessions: add `Stop sessions`, `Clear scrollback`, `Restart daemon` actions.
12. `terminal_line_height` row should display the multiplier (default 1, from Fixup prefs change)
    instead of px ("19 px").
