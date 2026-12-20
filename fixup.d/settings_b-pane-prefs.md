# SettingsB — pane_prefs.rs default changes and mobile/git additions (SettingsA-owned file)

File: `crates/lumen-state/src/pane_prefs.rs` (SettingsA-owned in ownership.tsv). Apply these default
changes from the audit (PDEF-02..PDEF-09, PDEF-11) and keep `permission: AgentPermission::Ask`
unchanged as an intentional safety deviation. Copy also kept at
`/tmp/r30/SettingsB-for-SettingsA.md`.

In `impl Default for PanePrefs` (`pane_prefs.rs:217-300`):
- PDEF-02: `trust_folders: false` -> `true`.
- PDEF-03: `show_titlebar_app_name: false` -> `true`.
- PDEF-04: `browser_memory_minutes: 1` -> `3` (MEMORY_MINUTES index 3 = "4 hours"; reference default 4 h).
- PDEF-05: `browser_link_routing: 0` -> `1` (Open in the system browser; reference `openLinksInApp: false`); `browser_modifier_shift: true` -> `false`; `browser_localhost_labels: true` -> `false`.
- BR-03: `browser_middle_click: 0` -> `1` (middle click opens the link; reference `terminalUrlMiddleClickBehavior: 'open'`).
- PDEF-06: `mobile_emulator_enabled: false` -> `true`.
- PDEF-07: `share_allow_publish: false` -> `true` (reference `artifactSharingEnabled: true`; keep `share_show_*_button: false` as-is).
- PDEF-08: `continue_after_limit: false` -> `true`.
- PDEF-09: `remove_fillers: false` -> `true`.

New fields requiring SettingsA's state API (SettingsB already stores its new UI state in
`settings/workflow.rs` so the UI compiles before this request is applied):
- `browser_kagi_session_link: String` default `""`; `http_proxy_url: String` default `""`;
  `http_proxy_bypass_rules: String` default `""`.
- Optional: `notify_volume: u8` default `100` (PDEF-11).
