# SettingsB — SettingsField variants for missing text rows

File: `crates/lumen-state/src/settings/nav.rs` (Fixup-owned). SettingsB panes currently skip the
text-entry parts of BR-02/BR-03/REM-01/SYS-04/SC-03 because `SettingsField` has no slot for them.
Requested additions (slug, id): `BrowserKagiSession` ("browser-kagi-session"),
`HttpProxyUrl` ("http-proxy-url"), `HttpProxyBypass` ("http-proxy-bypass"),
`RemoteUser` ("remote-user"), `RemoteIdentityFile` ("remote-identity-file"),
`RemoteJumpHost` ("remote-jump-host"). Also give `RemoteHost` state fields `user`, `identity_file`,
`jump_host` with empty defaults in `RemoteHost` struct. SettingsB will wire the rows once these
exist; no SettingsB-owned file is blocked today.
