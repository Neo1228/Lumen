section: Changed

- Each session keeps its own unsent message and attached images; switching sessions no longer carries text to another agent.
- Approval cards warn about deletes, forced pushes, administrator commands, scripts piped into a shell and secret files, and offer no "always allow" for them.
- Approval cards say where a command runs when it is another workspace or a worktree, and show the keys for Allow and Deny.
- System banners name the tool and workspace, not the command. The first request of each session always gets a banner; bursts add one "agents need you" summary.
- New command: go to the next agent that needs you (Mod+Alt+U).
- The attention count lists each waiting decision once, and clicking a banner with several waiting opens that list.
