section: Changed

- With `deniedCommands` or `deniedTools` in the administrator policy, Codex and ACP agents now ask Lumen about every call outside Plan mode, including Full access and Codex's sandboxed commands, so denied ones are refused. Build mode shows more approval cards.
- Codex now asks before it edits files or runs commands in Build and Accept edits. With the default "Ask before tools run" you get a card for each one (before, edits inside the project ran unasked); blocking tool calls now blocks them too. Automatic approvals behave as before. Codex older than 0.149 still runs commands it considers safe unasked.
- A turn with no way to ask for approval now refuses any call that needs one, and an agent CLI (Codex, Claude Code, ACP) is refused before it starts. Only Full access runs without asking; one-shot `codex exec` and `claude -p` without approvals run only in Plan or Full (Claude Code used to edit unasked in Build and Accept edits).
