File: crates/ui/src/style.rs
Add after `pub collapse: Option<bool>,` (line 73):

```rust
    /// Optional curve for the collapse height reveal, instead of COLLAPSE_OPEN / COLLAPSE_CLOSE.
    pub collapse_curve: Option<crate::runtime::Transition>,
```

and in `Style::default` after `collapse: None,` add `collapse_curve: None,`.

File: crates/ui/src/el.rs
Add after `pub fn collapse(mut self, open: bool) -> Self`:

```rust
    /// [`El::collapse`] with `curve` for both directions (compact agent expansion:
    /// `lumen_framework::transitions::COMPACT_EXPANSION`, 180 ms cubic-bezier(0.16, 1, 0.3, 1)).
    pub fn collapse_eased(mut self, open: bool, curve: crate::runtime::Transition) -> Self {
        self.style.collapse = Some(open);
        self.style.collapse_curve = Some(curve);
        self
    }
```

File: crates/ui/src/runtime/animate_collapse.rs
- `collect(el, depth, out: &mut Vec<(String, bool, Option<Transition>)>)` pushes
  `(key, open, el.style.collapse_curve)`.
- In `settle_collapse_targets`, `for (key, open, curve) in targets` and set
  `let transition = curve.unwrap_or(if open { transitions::COLLAPSE_OPEN } else { transitions::COLLAPSE_CLOSE });`
  instead of the existing open/close choice.

Why: ANI-03 — compact agent expansion grid rows use 180 ms cubic-bezier(0.16, 1, 0.3, 1), while
the shared collapsible default stays 200/180 ms ease-out. The content reveal helper
`compact_expansion_content` and `transitions::COMPACT_EXPANSION` are already in Motion's files and
time-stepped by `view/tests/motion_parts/ref_motion.rs`; when a compact-agent list is rendered it
uses `.collapse_eased(expanded, transitions::COMPACT_EXPANSION)` on the grid and
`.enter(compact_expansion_content(key))` on the content.
