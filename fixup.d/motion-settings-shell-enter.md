File: apps/lumen/src/view/settings/mod.rs

In `settings_page`, wrap all three returned settings shell rows with the shared enter helper
(`settings-shell-enter`: 180 ms ease-out, opacity 0 and translateY(8px) to settled, ANI-01):

- In the narrow `if !sheet_open` branch, on the returned `row()` add after `.align(Align::Start)`:
  `.enter(crate::view::widgets::enter::settings_shell(&format!("{key_prefix}settings.shell")))`
- In the narrow `sheet_open` branch, on the returned `row()` (the one with `.child(page)` and
  `modal_overlay`) add after `.align(Align::Start)`:
  `.enter(crate::view::widgets::enter::settings_shell(&format!("{key_prefix}settings.shell")))`
- On the final non-narrow `row()` returned at the end of `settings_page` add after `.align(Align::Start)`:
  `.enter(crate::view::widgets::enter::settings_shell(&format!("{key_prefix}settings.shell")))`

Why: the settings view shell has no enter motion; the helper lives in Motion-owned
`view/widgets/enter.rs` and is verified time-stepped in `view/tests/motion_parts/ref_motion.rs`.
