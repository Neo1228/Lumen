# SettingsB — Experimental pane description (Fixup-owned nav.rs)

File: `crates/lumen-state/src/settings/nav.rs`, `SettingsPane::description()` for
`Self::Experimental` (~line 223). Change `"Features that are still taking shape."` to
`"New features that are still taking shape. Give them a try."` (audit SYS-06, reference
`settings-navigation-*-sections.ts`). Also update any Korean table entry keyed by the old source.
