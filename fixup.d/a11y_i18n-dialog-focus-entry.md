# A11yI18n: call `enter_dialog_focus` when an overlay layer opens (audit G1-04, G7-03)

File: `crates/ui/src/runtime/build.rs`, fn `sync_input_layer`.

`Runtime::enter_dialog_focus()` (added in `runtime/focus.rs`, A11yI18n) focuses the first focusable key of a
newly active layer that holds `role=dialog|alertdialog`, ring hidden. Change: at the end of the
`if next_layer > self.active_layer { ... }` branch, after `self.active_layer = next_layer;` (move that
assignment above the call), add `self.enter_dialog_focus();`. Closing already restores the previous focus
through `focus_stack`. Without the call the method is unused by the runtime.

The scene is the new frame's scene at that point, so the call sees the dialog hits.
