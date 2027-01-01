# Tool-call policy

Where Lumen decides whether an agent's tool call runs. Files and symbols are named; search for the symbol.

A *policy decision point* (PDP) evaluates policy and renders the decision; a *policy enforcement point* (PEP) asks for decisions and enforces them.

## Decision points

### One decision, asked from many places

| Decider | Decides | Asked from |
| --- | --- | --- |
| `AdminPolicy::check_tool` (`common/src/admin_policy/mod.rs`, matcher `command.rs`) | administrator deny of a tool or shell command | `Pipeline::forbidden`; `native/gate.rs` (`screening`); `native/approval.rs`; `native/agent_tools.rs`; `mcp/manager.rs`; `agentproto/acp.rs`; `lumen-orchestration/src/check.rs` |
| `Pipeline::admit` (`lumen-workspace/src/tool_pipeline.rs`) | administrator deny, then gate hooks: allow, ask or deny; then plugins (`hook_gate/plugins.rs`), which can only deny | `native/agent_loop.rs` (every built-in provider); `agentproto/claude.rs`; `codex.rs`; `acp.rs`; `mcp/proxy.rs`; `native/gate.rs` (`screening`); `lumen-cli/src/cli/hook.rs` |
| `ProviderRegistry::check_policy` (`provider/src/registry/mod.rs`) | whether a turn may start: provider, mode, endpoint | every turn |
| `AdminPolicy::check_agent_command` (`mod.rs`), `claude_flags` (`mod.rs`) | whether a configured agent CLI may run unattended, and the deny flags Claude Code enforces itself | `lumen-orchestration/src/agent.rs`, `check.rs`; `claude.rs`; `agentproto/claude.rs` |
| `lumen_agents` `admin::allowed` (`lumen-agents/src/admin.rs`) | launch preset and arguments of a terminal agent | agent launch |

### One permission, two inputs

`Permission` (`provider/src/permission.rs`) is the one value a person chooses: Plan, Ask, Edit, Auto, Full, and two that are not offered, Refuse and Block, which are kept for stores that refused everything in Plan mode and outside it. `pair()` turns the value back into one mode and one approval policy. Everything that runs follows from that pair and never looks at the value: the flags of Claude Code and Codex, the MCP servers handed over, the mode of an ACP agent, the mode a remote host is sent, the roles of subagents and the hook. `permission_probe.rs` pins each of them for every pair of the older settings. `Permission::from_store` turns whatever a store holds (the value, the older mode and approval policy, both or neither) into one value, and the strictest wins. `StoredPermission` (`lumen-state/src/persist/store.rs`) reads and writes the keys through it, so no writer of a store can pass the older pair on or drop it. A state without a window opens only with a `HeadlessRun`, which says what its agents may do. `lumen-state/src/tests/permission.rs` runs every value against every kind of agent and call through the real adapters.

### Mode and "nobody to ask", decided in one place

`decide` (`provider/src/decide.rs`) takes the permission mode, whether a person has to see the call, whether it is already settled and whether there is an approval hook, and answers run, ask or refuse. Without a hook only Full runs anything, and nothing a person has to see. An agent CLI turn with no hook outside Plan and Full is refused before the agent starts (`registry/mod.rs`); the built-in agent refuses the first change.

| Caller | What it supplies |
| --- | --- |
| `native/approval.rs` (`request_approval`, used by the built-in agent) | effect of the call; secrets and network access are explicit. `plan_denied` refuses Plan mutations first |
| `agentproto/codex.rs` (commands, file changes, permission escalation) | gate verdict; in Full, a screened call is settled |
| `agentproto/acp.rs` (permission requests, file writes, terminals) | gate verdict; earlier allows are settled |
| `native/gate.rs` (`screening`) | the one wrapper around the hook of an agent CLI: gate hooks, then administrator deny, then the hook. "Always" becomes a single approval |
| `codex.rs` (`codex exec`), `claude.rs` (one-shot `claude -p`) | only Plan and Full run without a hook |

Outside `decide`: `codex.rs` `mcp_approval` and the question cards always decline without a hook; `agentproto/claude.rs` answers only Full without one; `native/subagents.rs` denies a stopped subagent.

The CLIs are kept asking when gate hooks screen calls **or** the administrator denies a tool or command (`codex.rs` `run`, `acp.rs` `keeps_asking`). In Plan they are not; a side call or a Plan turn with no hook is not screened by the administrator wrapper either (`registry/mod.rs`), and Codex older than 0.149 still runs its own known-safe commands unasked.

Codex also uses `untrusted` under Ask first and Edit freely without either (`codex.rs` `policy_for`): its `on-request` policy edits inside the workspace unasked, which would skip the user's approval choice. If Codex refuses that policy or answers with another, the turn does not start.

### Answering an "ask"

| Location | Answer |
| --- | --- |
| `lumen-state/src/approvals/companion.rs` (`approval_hook`) | Ask and Full show a card for what reaches them; Auto approves tool calls that are not explicit; Refuse and Block deny them |
| `approvals.rs` (`accept_edits_hook`) | approves ordinary, fully visible, low-risk edits |
| `provider/src/approval_rules.rs` | approves a command the user saved for this project (built-in agent, under Ask, Edit, Plan and Full) |
| `provider/src/approval_risk.rs` | what counts as risky: no "always", no saved rule, no accept-edits |
| `evidence/services.rs` | verification workers: the coordinator answers |
| `provider/src/types.rs` | unattended approve (tool calls that are not explicit) or deny |
| `lumen-bots/src/runner.rs`, `host.rs` | bots: owner approval, or deny |
| `lumen-cli/src/cli/ask.rs`, `remote/stdio.rs` | the permission of the run, refusing at once what would ask |

### Guards inside execution

The command sandbox (`common/src/sandbox`, `native/shell.rs`), protected-file revert (`native/gate.rs`), URL and SSRF checks (`common/src/web_policy.rs`), MCP tool pinning (`mcp/pins.rs`) and workspace trust restrict what an approved call can reach. They are enforcement mechanisms, not competing approvals.

### Why Codex is not gated by its own hooks

Codex has `PreToolUse` hooks, but they cannot carry an approval: `permissionDecision: "ask"` is not supported, a hook that errors, times out or answers badly lets the tool run, and a hook the user has not trusted is skipped. So `untrusted` stays the gate. If Codex drops it, turns stop with an explanation rather than run unasked; `scripts/real-tools.sh` checks the installed Codex's app-server schema for it.

A read-only command such as `ls` gets a card from Codex as it does from the built-in agent, which asks about every shell command under Ask first. "Always allow" answers repeats for the session.

## Decision

**One function for mode and approver; no new engine.** `Pipeline::admit` is the PDP for denial and gate hooks, and `decide` combines its verdict with the mode and whether anyone can answer. Answerers stay where they are: they are the human (or the user's standing choice) an "ask" goes to.

A general policy engine (Cedar, OPA) was not adopted: Lumen needs a third answer, "ask a person", and its rules are a few lists and a mode.

Order: deny wins, and a gate hook's allow does not skip the approval step. A plugin has no allow at all: it refuses or passes.

## Tests

`provider/src/agentproto/policy_tests.rs` covers how the agent adapters ask; `decide.rs` holds the whole decision matrix.
