# Remove unused ALPHA_NEUTRAL

File: `apps/lumen/src/view/theme.rs` line ~291.
Change: delete `pub(super) const ALPHA_NEUTRAL: u8 = 16;` (and its doc comment).
Reason: the window-control hover fill now uses the accent token (reference `.window-control:hover`),
so the constant has no user and trips `dead_code`.
