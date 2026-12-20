File: apps/lumen/src/view/field.rs

Add a variant of `single_line_body` that accepts a caret flash and key the flashed caret:

1. Keep `single_line_body` as a wrapper:

```rust
pub(in crate::view) fn single_line_body(
    state: &State,
    key: &str,
    field: &TextField,
    focused: bool,
    placeholder: &str,
    width: f32,
    look: FieldLook,
    origin: Option<(f32, f32)>,
) -> El {
    single_line_body_eased(state, key, field, focused, placeholder, width, look, origin, None)
}
```

2. Rename the existing body to `single_line_body_eased` with an extra final parameter
   `caret_flash: Option<lumen_framework::Flash>`.
3. Change `fn caret(height: f32)` to `fn caret(key: &str, height: f32, caret_flash: Option<lumen_framework::Flash>) -> El`:
   build the same row and finish with:
   ```rust
   match caret_flash {
       Some(flash) => base.key(format!("{key}.caret")).flash(flash),
       None => base.blink(),
   }
   ```
4. Both `caret(...)` call sites inside `single_line_body_eased` pass `(key, look.height, caret_flash)`.

File: apps/lumen/src/view/shell/new_tab.rs

Import `single_line_body_eased` from `crate::view::field` and in `new_tab_popover` replace the
`single_line_body(...)` call's `Some((input_x + 13.0, input_outer_top + 10.0)),` argument tail with:

```rust
        Some((input_x + 13.0, input_outer_top + 10.0)),
        Some(crate::view::widgets::enter::tab_entry_caret()),
```

Why: ANI-07 — the tab-entry caret is 850 ms step-end (425 ms on / 425 ms off), not the 530 ms
platform half-period of `El::blink`. `tab_entry_caret()` is in Motion-owned `view/widgets/enter.rs`
and time-stepped by `view/tests/motion_parts/ref_motion.rs`.
