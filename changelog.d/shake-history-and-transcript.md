section: Fixed

- Stopping, quitting or forking during compaction, or sending from a second window, no longer hides the earlier chat from the model. A compaction that did not finish says so.
- A summary that mentions compaction is no longer mistaken for one still being written.
- The context meter leaves out messages that compaction summarized, and no longer drifts after turns that used tools.
- A prompt too large for the model no longer makes the next one fail too, and `/shake` can trim it.
- `/shake undo` holds until you shake again. Text that cannot be stored is sent whole.
- A deleted chat's stored text is removed once the delete can no longer be undone.
- File rewind points stay on their replies after compaction.
- Selections show on code blocks, your messages and inline code.
- Opening a tool call no longer draws the next message over it. Find scrolls to the matching line, including in folded prompts, tables and wide code.
- The reading position holds when the window is resized, and a streaming code block keeps its wrap setting.
