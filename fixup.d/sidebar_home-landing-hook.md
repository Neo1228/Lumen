# SidebarHome: show the no-project landing in the empty chat

File: `apps/lumen/src/view/chat/mod.rs`, function `tail_items` (owned by ChatAgents).

The landing (`view/sidebar_home_parts/landing.rs`) is finished and replaces the empty-chat intro
only while no project exists and the chat has no messages, so the composer stays usable. It
needs one hook where the intro is built. Replace

```rust
    let mut items = Vec::new();
    if session.messages.is_empty() {
```

with

```rust
    let mut items = Vec::new();
    let landing = session.messages.is_empty()
        && crate::view::sidebar_home_parts::landing::wanted(state);
    if landing {
        items.push(crate::view::sidebar_home_parts::landing::no_project_landing(state, chat_w));
    }
    if session.messages.is_empty() && !landing {
```

Reason: the intro is built in this function and no SidebarHome file renders inside the transcript.
Until the hook lands, `landing::wanted` and `landing::no_project_landing` are unused (dead-code
warnings); the merger may add `#[allow(dead_code)]` only if it applies the hook later than the rest.
