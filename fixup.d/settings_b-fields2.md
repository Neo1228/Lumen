# SettingsB r67 — SettingsField additions for SSH target, proxy and Kagi rows

File: `crates/lumen-state/src/settings/nav.rs` (Fixup-owned `SettingsField` enum + `slug` match).

Add these variants (keys are the slug shown in `settings.field.<slug>`):

- `RemoteUser` -> `"remote-user"`
- `RemoteIdentity` -> `"remote-identity"`
- `RemoteJump` -> `"remote-jump"`
- `ProxyUrl` -> `"proxy-url"`
- `ProxyBypass` -> `"proxy-bypass"`
- `KagiSessionLink` -> `"kagi-session-link"`

Add the same names in the exhaustive `slug()` match. Also accept them in
`settings_ui.text/set_text` if that match is exhaustive (it is generated from `slug()`).

Reason: REM-01 (SSH target user / identity file / jump host), SYS-04 (HTTP proxy URL
and bypass rules) and BR-02 (Kagi session link form) cannot render editable rows
without these fields. The SettingsB view consumers are ready to be wired as soon as
the variants exist; no new persistence is involved (the field map already stores text
by slug). No other shared file change is needed.
