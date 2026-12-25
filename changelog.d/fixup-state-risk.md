section: Fixed

- Undoing the deletion of a long chat that had left memory brings its transcript back.
- Export, fork, search, history rows, usage totals and `sessions.read` see the messages of chats that are not in memory, and their attached images are no longer pruned.
- Removing or stopping an SSH port forward closes it: forwards no longer share a background connection.
- Updating a skill no longer loses it when the copy fails, and a locally edited copy is kept aside.
- Editing an MCP server keeps the settings the form does not show.
- Unreadable quick commands and workspace preferences are copied to `.corrupt` before they are replaced.
- Bulk delete and export in History act only on the selected rows the filters show.
- A port forward's error output is read while it runs, and file reads over IPC stop at their limit.
