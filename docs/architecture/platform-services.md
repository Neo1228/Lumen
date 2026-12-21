# Platform services

`crates/lumen-platform` holds the services that are independent of the UI. `lumen-state` owns the live instances and drives them from `State::tick` (one slot in the tick registry, throttled to 100 ms); `lumen-cli` uses the client halves.

| Module | What it is | Hermetic tests |
| --- | --- | --- |
| `version` | Semantic versions with pre-release ordering | Unit tests |
| `http` | https-only outbound client (loopback `http` allowed), manual redirects re-validated per hop, SSRF check via `lumen-common` | Fake server |
| `updater` | Channels, GitHub and manifest feeds, signature and checksum verification, resumable download, bounded tar/zip staging, helper-script install, rollback, schedule | Fake release server, fake macOS `.app` and Windows `.zip` bundles, real POSIX helper on the host and PowerShell on Windows |
| `telemetry` | Consent state machine, closed event registry, local log, outbox, optional upload | Fake collector |
| `crash` | Report store, breadcrumbs, redaction, issue link, optional upload, panic hook | Fake collector, a panicking thread |
| `ipc` | Private local endpoint, capability tokens, client | Real sockets with a fake app loop |
| `mcp` | MCP server over any `BufRead`/`Write` with capability-gated tools | A scripted MCP client, then end to end over a real IPC endpoint |
| `testing` (feature `test-support`) | `FakeServer` (routes, ranges, cut connections, redirects) and archive builders | n/a |

Design points:

* The UI thread is the only thread that touches `State`: IPC connection threads authenticate, check the capability and hand a `Call` to the tick, which answers it.
* Every outbound request goes through `http::check_endpoint`: `https` only, `http` for loopback, no embedded credentials.
* Nothing network-facing runs unless the user turned it on: update checks are manual until a mode is chosen, telemetry and crash upload need an opt-in plus a configured endpoint, and the IPC endpoint is local.
* Secrets: tokens and signing keys are 0600; token secrets are never logged or stored in the clear (scoped tokens), crash reports and breadcrumbs are redacted before they are stored.

See also the [updates guide](../guide/updates.md), the [telemetry and crash guide](../guide/telemetry-and-crash-reports.md), the [MCP guide](../guide/mcp-server.md), and the [IPC reference](../reference/ipc.md).
