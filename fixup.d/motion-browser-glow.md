File: apps/lumen/src/view/browser.rs

In the `if let Some(cursor) = &ui.agent_cursor` block, before the `browser.agent_cursor` element,
add the glow layer animated with the shared helper (`browser-agent-glow-breathe`: 2.4 s ease-in-out
infinite, opacity 0.55 <-> 1, ANI-08):

```rust
        view = view.child(
            row()
                .key("browser.agent_cursor_glow")
                .size(Size::Fixed(22.0), Size::Fixed(28.0))
                .absolute((cx - 4.0).max(0.0), (cy - 4.0).max(0.0))
                .border(accent(), 1.0)
                .radius(6.0)
                .flash(crate::view::widgets::enter::browser_agent_glow()),
        );
```

Why: the cursor has no breathing glow; the helper lives in Motion-owned
`view/widgets/enter.rs` (reduced motion holds it steady) and is verified time-stepped.
