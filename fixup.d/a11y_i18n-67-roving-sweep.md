# fixup request: a11y sweep expected Tab stops use Runtime::tab_stops (A11yI18n-67, G1-05/G1-06)

File: `apps/lumen/src/view/tests/a11y.rs` (Fixup-owned), function `scene_contract_problems`
(the block starting with the comment "Every scene with a focusable control shows the focus ring").

Reason: `Runtime::focus_next` / `focus_previous` now follow landmark order (main content first,
`navigation` landmarks last) and collapse roving groups (`tab` in `tablist`, `menuitem*` in a
menu, `radio` in a group, `option` in a `listbox`) to one Tab stop. The sweep currently builds
`expected` from every focusable hit, so it reports the roving group members as skipped.

Exact change: replace

```rust
    let (target, expected) = {
        let hits = &runtime.scene().hits;
        let top = hits.iter().map(|hit| hit.layer).max().unwrap_or(0);
        let top_keys: Vec<String> = hits
            .iter()
            .filter(|hit| hit.focusable && hit.layer == top)
            .filter_map(|hit| hit.key.as_deref().map(str::to_owned))
            .collect();
        // A popup layer without focusable rows (a menu or list driven by the keyboard handler)
        // keeps focus where it was, so only the base layer has a control to focus.
        let target = top_keys.first().cloned().or_else(|| {
            hits.iter()
                .filter(|_| top == 0)
                .find(|hit| hit.focusable && hit.key.is_some())
                .and_then(|hit| hit.key.as_deref().map(str::to_owned))
        });
        (target, top_keys)
    };
```

with

```rust
    let expected = runtime.tab_stops();
    let target = expected.first().cloned();
```
