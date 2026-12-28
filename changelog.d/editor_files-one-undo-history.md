section: Fixed

- Undo in Vim mode after switching editor tabs could apply another file's edit to the open one. Each buffer now has its own undo history.
- Turning Vim mode on or off no longer loses undo steps, and a multi-cursor edit stays undoable after later typing.
- Extra cursors and Vim marks no longer carry over to another tab.
