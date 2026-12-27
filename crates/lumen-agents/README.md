# lumen-agents

The catalog of agent CLIs Lumen launches in terminal tabs, and the pure logic around it. No UI, no app state, no network.

## Public surface

- `catalog`: 47 launch modes as static data (`AgentSpec`): detect command and aliases, required commands, launch command, prompt injection mode, resume form, trust preflight, Full access and Approve edits presets, environment, install, login and update hints, icon family. `spec`, `canonical_id` (ids from earlier versions map to current ones).
- `detect`: PATH, login-shell PATH and install-folder lookup, `--version` probes on three workers (`detect_all`).
- `launch`: `plan` builds the exact program, argv, environment and post-start paste for a prompt (six injection modes, drafts, resume, permission presets, the root guard). No shell is involved.
- `ready`: whether a started TUI's composer accepts a paste, judged from a screen snapshot.
- `trust`: opt-in folder-trust writers for Claude, Codex (`toml_edit`), Cursor, Copilot, Qoder, Qwen Code, Antigravity and Kimi.
- `failure`: classification of a failed launch (not installed, permission, runtime, trust prompt, sign-in, usage limit, network, crash) with follow-up actions.
- `sleep`: which idle agent tabs may hibernate and the record that wakes them.

## Dependencies

`lumen-core`, `serde`, `serde_json`, `toml_edit`, `sha2`. Also `lumen-common`, `ureq`.

## Test

```sh
cargo test -p lumen-agents
UPDATE_GOLDEN=1 cargo test -p lumen-agents --test golden   # regenerate tests/golden/launch_plans.txt
```

Tests use fake CLIs (shell scripts) on a temporary PATH and a temporary home folder; the golden file pins the launch plan of every agent in six scenarios.

## Status

Catalog data follows the reference launch modes; only Claude, Codex and Copilot were checked against their published documentation (see the round 29 research note). See [Agent CLIs](../../docs/guide/agent-clis.md) and the [crate map](../../docs/architecture/crates.md).
