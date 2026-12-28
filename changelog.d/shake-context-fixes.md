section: Fixed

- A long turn now replays its newest tool calls to the next turn and names the older ones it leaves out.
- A new Claude Code, Codex or ACP session keeps the compaction summary.
- A note added to the chat no longer restarts an external agent's session.
- An `@file` attachment stays in the conversation after the turn that sent it.
- `/compact` and `/shake` go to an agent that has its own command of that name.
- The history budget reserves room for tool definitions and the skills index.
- Direct Anthropic and Gemini turns work in the other repositories of a task, respect an agent's token budget and keep two identical calls apart.
- Direct Anthropic keeps redacted reasoning and prices cache writes; direct Gemini follows the effort level and counts thinking tokens.
