File: apps/lumen/src/view/chat/mod.rs / apps/lumen/src/view/chat/messages.rs

The quiet-turn leave motion helper is ready in Motion-owned `view/widgets/enter.rs`:
`quiet_turn_leave(key)` (580 ms linear: 300 ms ease fade, then 280 ms cubic-bezier(0.2, 0, 0, 1)
vertical collapse with a -16 px gap, ANI-09). Lumen's transcript currently drops a settled turn's
row immediately. When ChatAgents keeps a leaving quiet turn row mounted for the exit, put
`.enter(crate::view::widgets::enter::quiet_turn_leave(&format!("chat.turn.{key}")))` on the row
container; the runtime plays the fade-then-collapse ghost when the row key disappears. Do not put
the helper on rows that mount normally: the enter transition is zero so mount is instant, and the
exit ghost handles the leave.

Why: the transcript needs the leaving-row lifecycle from ChatAgents; Motion supplies the exact
timing and verified runtime behavior.
