# fixup request: focus ring tests read the computed ring colour (A11yI18n-67, G1-01/G1-02)

Files: `crates/ui/src/tests/focus/ring.rs` line 38 and `crates/ui/src/tests/focus/layers.rs`
line 63 (Pixel-owned).

Reason: `focus_ring_style` now pulls `theme.ring` toward the text colour in 10% steps until it
clears 3:1 against every chrome surface (window, card, sidebar, worktree sidebar, accent fills).
In the dark theme that makes the painted colour #8c8c8c instead of the raw `theme.ring` #737373,
so the two tests that compare `border_color == rt.theme().ring` no longer find the ring.

Exact change in both files: replace

```rust
    let ring_color = rt.theme().ring;
```

with

```rust
    let ring_color = rt.focus_ring_color();
```
