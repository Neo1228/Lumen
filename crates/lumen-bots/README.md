# lumen-bots

Persistent agent teammates for Lumen: named bots with a home folder (`SOUL.md`, `MEMORY.md` with anchored facts, history and undo), an agent and permission mode, a work scope (home, project folder or git worktree), schedules and chat connectors. Connectors speak the services' own protocols directly with no hosted relay: Telegram long polling, Slack Socket Mode and the Discord Gateway. Routing applies allow-lists and per-bot policy, and hermetic fake servers (`test-support`) cover the connectors in tests.

See [the architecture guide](../../docs/architecture/crates.md) and the [Bots guide](../../docs/guide/bots.md).

## Dependencies

`lumen-core`, `lumen-common`, `lumen-integrations`, `lumen-provider`, `lumen-workspace`, `rusqlite`, `serde`, `serde_json`, `ureq`.
