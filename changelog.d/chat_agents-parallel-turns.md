section: Fixed

- Each chat runs its own turn: up to three at once, one writing turn per folder. A prompt that has
  to wait says which chat or limit it waits for. Approvals, stop, checkpoints and the restart
  recovery belong to their own turn.
- "Send now" and Cmd+Enter only ever stop the chat they send to.
- The approval card and its keys answer only the chat on screen. Another chat that waits is named
  under the transcript, with a button that opens it.
- A subagent that can write counts as its folder's writer, and Stop ends only that chat's
  subagents.
- Drafting a commit message or pull request no longer waits for other chats, "continue when the
  limit lifts" goes to the chat that hit the limit, and a failed turn names the provider that ran it.
- "Send to agent" no longer presses Enter in a terminal agent that is working or asking for
  permission: the message is queued until it is idle. With no reported state it is pasted and left
  for you to send.
- A "checks failed" notification opens that pull request's Checks tab and offers "Fix with agent".
- A Claude or Codex conversation resumed from History opens in its own workspace as an agent tab.
