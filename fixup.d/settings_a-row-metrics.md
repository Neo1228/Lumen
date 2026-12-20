  File: apps/lumen/src/view/settings/metrics.rs, rows.rs, mod.rs, nav.rs (Fixup-owned row builders and router)
  Change: AuditMotionPixel62 SET-01..SET-14 (settings shell geometry). All live in shared row builders, so SettingsA did not touch them. Verify each against a 4x render before applying; metrics.rs documents 12.5px / 17px descriptions (`text-settings-detail`) that the audit calls 12px / 16px, so SET-02 and SET-13 may be a false positive.
    - SET-01: ROW_H_COMFORTABLE_PX 59.0 -> 64.0 (pad_y 12 + 20 title + 4 gap + 16 desc) only if DESC line height is changed to 16 (SET-13); otherwise keep 59.
    - SET-02 / SET-13: DESC_FS_PX 12.5 -> 12.0, DESC_LINE_H_PX 17.0 -> 16.0, LABEL_H_* 41 -> 40.
    - SET-03: CARD_RADIUS_PX 12.0 -> 14.0.
    - SET-04: CARD_PAD_X_PX 21.0 -> 20.0.
    - SET-05: rows.rs group card: draw `shadow-xs` (1px, 5% black).
    - SET-06 / SET-08: settings shell sits 16px right of the window edge in the reference (sidebar x16..272, content max-w 784 centred in the rest).
    - SET-07, SET-10, SET-11, SET-12: nav row fill / selected pill colours and search field geometry in nav.rs.
    - ANI-01: 180ms ease-out enter (opacity 0 -> 1, translateY 8px -> 0) on the settings page wrapper in mod.rs.
  Why: pixel parity of the Settings shell; every pane inherits these constants.
