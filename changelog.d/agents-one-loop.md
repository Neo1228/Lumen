section: Changed
- Direct Anthropic and Gemini chats run the same agent loop as the built-in agent: subagents, parallel reads and the same stop, retry and budget rules.
- A reviewer's `status: ok` or `success` no longer approves. A custom reviewer script that relied on it must print `{"approved": true, "summary": "..."}`.
- `claude -p` and `codex exec` reviewers are given the verdict shape as a JSON schema.
