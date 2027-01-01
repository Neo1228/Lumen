section: Changed
- The approval card has one Allow and one Deny, each showing its key, and at most one choice that remembers the command. Choices for each file and hunk wait behind Choose parts.
- The card shows the command first and in a larger size, and says where it runs, whether it runs inside the sandbox and what it can touch there.
- "Can't be undone" appears only when Lumen knows it, and Allow is not the highlighted answer for a risky call.
- A closed group of tool calls names the files it touched, changed files first.
- "Always allow" covers what its label names and no more, for Claude Code, Codex and ACP agents too: the exact command, the domain of a web page, or one MCP tool. Claude Code's edit cards no longer offer it; choose Edit freely to have ordinary edits in the project run without asking.
- The card, also on the phone, says when Lumen does not know what a command changes, and recognises more commands that take something away for good: database statements, cloud and container deletions, writes outside the project, also behind sudo.
