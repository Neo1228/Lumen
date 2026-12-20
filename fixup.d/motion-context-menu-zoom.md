File: apps/lumen/src/view/context_menu.rs

In `fn panel` replace:

```rust
        .enter(crate::view::widgets::enter::popover(
            &key,
            if level == 0 {
                crate::view::widgets::enter::Side::Bottom
            } else {
                crate::view::widgets::enter::Side::Right
            },
        ))
```

with:

```rust
        .enter(crate::view::widgets::enter::context_menu(
            &key,
            if level == 0 {
                crate::view::widgets::enter::Side::Bottom
            } else {
                crate::view::widgets::enter::Side::Right
            },
        ))
```

Why: ANI-12 — context and dropdown menus open at zoom 0.98 (`zoom-in-[0.98]`) and close at 0.95
(`zoom-out-95`), 150 ms ease and 8 px slide; `popover()` keeps 0.95 for popovers/tooltips (ANI-13).
