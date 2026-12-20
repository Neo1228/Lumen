# Window control inset 132 -> 138 (only if the caption buttons grow to 46px)

Files: `apps/lumen/src/view/inspector/files.rs:21`, `inspector/viewer_header.rs:140`,
`forge_checks.rs:18`, `shell/app_menu.rs`-adjacent `(8.0, 132.0)` in `view/app_menu.rs:38`.
Reference caption buttons are 46px wide (`assets/main.css:2697`); Lumen draws 44px (3 x 44 = 132).
SidebarHome keeps 44 so the hard-coded insets still clear the buttons. To reach 46px, replace the
four literals by one shared constant `WINDOW_CONTROLS_W` (3 x 46 = 138) and then set
`BUTTON_W = 46.0` in `view/shell/window_controls.rs`.
