section: Changed

- Streaming and typing in long chats cost far less per frame: the context ring recounts only the messages that changed.
- The file tree watches the workspace on its own thread, and runs one `git status` at a time, so large workspaces no longer hitch.
- Saving no longer waits for the composer draft to reach the disk; the transcript is still written only after the draft.
- `LUMEN_LOG_SLOW_TICKS=1` names background steps that take longer than a frame.
- The release performance gate now also checks frame, context, tick and save budgets.
