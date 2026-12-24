section: Fixed
- The restore confirmation lists every changed file on wrapped lines instead of cutting the list off.
- Restoring files now names files changed since the checkpoint, saves their current contents first, waits for turns writing in the folder, stays with its own chat and expires.
- A subagent's edits are recorded for the chat that started it, in its own folder.
- A follow-up runs in its chat's folder, and queued or auto-continued prompts keep their model.
- A worktree with a running or queued chat turn is not removed or archived.
- Deleting a chat takes its queued prompts with it, and undo brings them back.
- Usage-limit banners use only their own chat's rate-limit headers.
- Nested folders allow one writer, `/clear` leaves a running reply alone, and quitting says that queued messages are discarded.
