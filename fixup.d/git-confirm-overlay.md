# Fixup request: render the SCM confirmation modal at the window root

File: `apps/lumen/src/view/mod.rs` (in `view()`, right after the
`if let Some(overlay) = shell::dialogs::nav_dialog_overlay(...)` block):

```rust
    if let Some(overlay) =
        inspector::source_control_menus::confirm_overlay(state, width, height)
    {
        root = root.child(overlay);
    }
```

Reason: the discard / branch-delete / stash-drop / undo confirmations moved from an
inspector-local card to a centred 420px full-window modal with a full-window scrim
(`inspector::source_control_menus::confirm_overlay`, Git-owned). The inspector pane is
clipped to its own width, so the overlay must be appended at the window root. The
function returns `None` when no confirmation is pending, so nothing changes otherwise.
Fixes SCM-01..07/SCM-10 (`scm-confirm`, `scm-branches-confirm`, `light-scm-confirm`).
