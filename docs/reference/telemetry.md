# Telemetry reference

Telemetry in Lumen is opt-in, off by default and local-first. This page is the complete list of what can ever be recorded. The table below is generated from the event registry in `crates/lumen-platform/src/telemetry/events.rs` and a test keeps the two equal.

## Rules

- Nothing is recorded until you answer the first-run dialog with **Turn on**, or flip **Settings > Privacy > Keep a usage log on this computer**. The default and the answer to a stray key press is off.
- `DO_NOT_TRACK=1`, `LUMEN_TELEMETRY_DISABLED=1` and any CI environment (`CI`, `GITHUB_ACTIONS`, `GITLAB_CI`, `BUILDKITE`, `TF_BUILD`, `JENKINS_URL`) switch everything off, whatever you chose.
- Recorded events go to a local log (`<data dir>/telemetry/events.jsonl`, newest 500 kept). Nothing leaves the computer unless you also configure an endpoint with `lumen telemetry endpoint <url>`. Lumen ships no endpoint.
- The endpoint must be `https://` (plain `http://` only for `localhost`) and must not embed credentials.
- Events are validated against the registry: unknown events and properties, free-form strings, paths, file names and prompts are rejected. Enum values, booleans, bounded counts and the app version are the only value types.
- Time stamps are rounded down to the minute. Each event kind is rate limited per minute and a session accepts at most 1000 events.
- The install id is a random 128-bit value created when you opt in and deleted when you opt out. It is not derived from the machine, the user or the network.
- **View log** (Settings > Privacy, or `lumen telemetry log`) shows every logged event and the exact JSON body of the next upload (`lumen telemetry preview`). **Delete data** (or `lumen telemetry delete`) removes the log and the outbox in one step; opting out also deletes the install id.

## Events

| Event | When | Properties (allowed values) | Max per minute |
|---|---|---|---|
| `app_opened` | The app started. | `version`: app version; `os`: macos, linux, windows; `arch`: x86_64, aarch64 | 2 |
| `feature_used` | A feature area was used at least once in this session. | `feature`: settings, ipc, terminal, editor, browser, search, agents, git, plugins, orchestration, forge, automations, bots | 30 |
| `agent_run_finished` | An agent turn ended. | `backend`: native, cli_agent, other; `outcome`: completed, failed, cancelled | 20 |
| `update_check` | An update check finished. | `outcome`: available, up_to_date, failed; `channel`: stable, beta | 5 |
| `update_applied` | An update install ended. | `result`: applied, failed, rolled_back; `channel`: stable, beta | 5 |
| `crash_dialog` | The crash report dialog was answered. | `action`: copied, deleted, sent, issue_opened, dismissed | 5 |
| `telemetry_opt_in` | The user turned telemetry on (opting out records nothing). | none | 2 |

## Upload format

When an endpoint is configured, queued events are sent in batches of at most 50 as one `POST` with `Content-Type: application/json`:

```json
{
  "schema": 1,
  "install_id": "<random hex>",
  "app_version": "0.1.0",
  "platform": "macos",
  "arch": "aarch64",
  "events": [{ "event": "feature_used", "ts": 1796119200, "props": { "feature": "terminal" } }]
}
```

A non-2xx answer keeps the events queued. Redirects are not followed for uploads.
