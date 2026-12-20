File: apps/lumen/src/view/shell/workspaces.rs

On the expanded workspaces list `col().key("sidebar.workspaces")` add the vertical clip fold enter
(`sidebar-workspaces-fold` / `-unfold`: 180 ms cubic-bezier(0.16, 1, 0.3, 1), ANI-10):

```rust
        .enter(crate::view::widgets::enter::sidebar_fold("sidebar.workspaces", 0.0))
```

The list disappears when the section is folded, so its exit ghost plays the upward clip fold;
reopening replays the unfold. Reduced motion settles at once.

File: apps/lumen/src/view/dashboard.rs

On the card root `col().key(format!("dashboard.card.{}", index))` in `dashboard_card` add the board
card enter/exit helper (enter 240 ms cubic-bezier(0.2, 0, 0, 1) from opacity 0 + scale 0.96, exit
180 ms cubic-bezier(0.4, 0, 1, 1), ANI-11):

```rust
        .enter(crate::view::widgets::enter::board_card(&format!(
            "dashboard.card.{index}"
        )))
```

The 260 ms cubic-bezier(0.2, 0, 0, 1) group move curve is exported as
`lumen_framework::transitions::BOARD_MOVE`; Lumen's flow layout has no view-transition position
tween, so the card enter/exit is the supported part.

Why: sidebar folds and board cards flip/paint immediately with no motion.
