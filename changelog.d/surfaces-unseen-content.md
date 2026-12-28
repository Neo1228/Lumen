section: Fixed

- A change to a large file is shown in full again: Claude Code, Codex and the built-in agent's card now diff text files up to 8 MiB and page through them, so a small edit of a long file stays a small hunk.
- A binary file, or one too large to show, is no longer approved blind or mistaken for a new file. The card names its type, its size and SHA-256 before and after, can open the current file, and offers "Approve without viewing" in place of Allow. Accept edits asks about such a file.
- The phone page, `lumen approvals approve --without-viewing`, the SSH prompt (`/approve unseen`) and the MCP tool `lumen_approval_resolve` (`seen`, `without_viewing`) follow the same rule, so an MCP client can approve long requests again.
- Claude Code's MultiEdit and NotebookEdit cards show what they would write, and a tool Lumen does not know shows its whole input, not only the agent's description of it.
- A click aimed at one toast no longer approves the request of the toast that just took its place.
- Accept edits now approves MultiEdit, NotebookEdit and large text edits without asking, because these now carry a diff that can be screened; before, they asked. Edits to secrets or outside the workspace, deletions and files that cannot be shown still ask.
- A Codex file change that Codex asks about without describing needs "Approve without viewing". Changes that arrive after the item started reach the card, and a long turn no longer loses track of later ones.
