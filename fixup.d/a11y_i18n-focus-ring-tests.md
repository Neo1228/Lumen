# A11yI18n: focus ring is now opaque (WCAG 1.4.11)

Commit "fix(ui): opaque focus ring with 3:1 contrast" in `crates/ui/src/runtime/focus.rs` draws the default
ring at alpha 255 (mixed toward the text colour only when `ring` vs `bg` < 3:1, which the dark theme never needs).

Two Pixel-owned tests still expect the old 50% ring. Exact change:

- `crates/ui/src/tests/focus/ring.rs:38`: `let ring_color = rt.theme().ring.alpha(128);` -> `let ring_color = rt.theme().ring;`
- `crates/ui/src/tests/focus/layers.rs:63`: same replacement.

Reason: audit G1-01/G1-02 (ring 1.88:1 dark, 1.54:1 light as drawn).
