section: Added

- The command table now carries the reference-compatible groups (bot, linear, jira, slack, google, playwright verbs, orchestration, terminal, tab, repo, automations, computer, skills, artifacts, MCP, and the rest) with native handlers backed by Lumen stores and the control endpoint.
- `--help`/`-h` works on every command and group (`lumen ask --help`, `lumen mcp --help`, `lumen help bogus` exits 1); global flags like `--json` may precede the command; unknown flags list valid flags and a suggestion; unknown commands are not treated as missing paths.
- `--json` success and failure use the reference envelope (`{id, ok, result, _meta}` / `{id, ok:false, error, _meta}`), errors stay off stderr with `--json`, and all failures exit 1 except the `lumen plugin` contract codes 2 and 3 and duplicate `lumen serve` exit 3.
- `status --json` reports app/runtime/graph readiness fields and `status` text prints readiness lines; fresh `status`/`sessions` queries no longer create data files. `file open` opens a tab without printing contents, accepts `--line`/`--column`/`--focus`, and only falls back to the queue when no app answers.
