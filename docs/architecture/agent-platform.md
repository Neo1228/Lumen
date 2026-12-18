# Agent platform

## Scope

`lumen-agent-core`, `lumen-agent-policy`, `lumen-agent-runtime`, and `apps/agent-console` form a secondary agent execution and observation stack separate from the desktop app. The platform owns policy, sandbox scope, approvals, cost, and tracing; harnesses are replaceable execution adapters. The current implementation is a deterministic scripted harness with a simulated sandbox.

## Plane structure

```mermaid
flowchart TB
  subgraph UI["Console"]
    CONSOLE["apps/agent-console<br/>lumen-ui + lumen-render"]
  end
  subgraph CP["Control plane"]
    REG["Agent registry and discovery"]
    RUN["Sessions and run state"]
    POL["Policy decisions and approvals"]
    COST["Cost ledger (Usd)"]
    TRACE["Trace events"]
  end
  subgraph EP["Execution plane"]
    HARNESS["ScriptedHarness"]
    SANDBOX["SandboxExecutor"]
    PLATFORM["Platform"]
  end
  CONSOLE --> PLATFORM
  PLATFORM --> REG & RUN & POL & COST & TRACE
  PLATFORM --> HARNESS --> SANDBOX
  POL --> SANDBOX
```

## Crates

| Crate | Responsibility |
| --- | --- |
| `lumen-agent-core` | Shared contract types: `Workspace`, `AgentSpec`, `AgentFramework`, `Capability`, `SandboxProfile`, `RegistryCard`, `Discovery`, `Session`, `Run`, `RunStatus`, `ToolKind`, `ToolCall`, `PolicyDecision`, `ToolOutcome`, `Usd` |
| `lumen-agent-policy` | Pure default-deny `PolicyEngine::evaluate(agent, call)` and `redact_secret`. No file, network, or credential access |
| `lumen-agent-runtime` | `Platform`: start and step scripted runs, approve/reject, cancel, emergency stop, resume, query workspaces/agents/runs/sessions, sum costs, discover cards |
| `lumen-agent-runtime::harness` | Deterministic `ScriptedHarness` |
| `lumen-agent-runtime::sandbox` | `SandboxExecutor` reusing `lumen_agent_policy::{path_in_scope, url_in_scope}` |
| `apps/agent-console` | Native GPU console: `a` approve, `r` reset, `q`/`Esc` quit |

## Tool-call principles

1. Default deny: unknown tools and messages are rejected.
2. Double check: even when policy allows a call, the sandbox re-checks file and network scope.
3. Single-use approval: an approval ID is consumed once; reuse is rejected.
4. Credential isolation: agents never receive raw keys. `SecretRead` is always denied and credential-shaped values are masked as `[REDACTED]`.
5. Fail closed: policy evaluation failure, scope-check failure, or missing evidence is never a pass.

## Tool-call flow

```mermaid
sequenceDiagram
  participant H as Harness
  participant P as Platform
  participant E as PolicyEngine
  participant S as SandboxExecutor
  H->>P: propose ToolCall
  P->>E: evaluate(agent, call)
  alt Deny
    E-->>P: rule and reason
    P->>P: record trace, no side effect
  else Ask
    E-->>P: approval request
    P->>P: PendingCall (run, turn, tool, rule, expiry)
    Note over P: wait for user approval
    P->>S: consume approval, check scope
    alt scope passes
      S-->>P: Verified, record cost and trace
    else scope fails
      S-->>P: Denied, no execution
    end
  else Allow
    E-->>P: allow
    P->>S: check scope
    S-->>P: Verified or Denied
  end
```

When the sandbox refuses an approved call, the approval is recorded as `Denied` rather than consumed and left `AwaitingApproval` forever. The run continues.

## Scope checks

- `lumen_agent_policy::{path_in_scope, url_in_scope}` is the single rule set. Blocked paths ignore case; URL host parsing blocks parser-disagreement bypasses.
- Path comparison is lexical. Symlink resolution is left to an OS sandbox; the scripted harness simulates I/O.
- Real OS isolation (Landlock, seccomp, namespaces, microVM) is not implemented.

## Console

`apps/agent-console` uses `lumen-ui` and `lumen-render` to show approvals, policy, cost, and run state. The same renderer produces headless `--snap` and `--tree` output. The console is a client of the platform, not the platform itself.

## Current limits

- No real external harness adapters; only the scripted harness exists.
- No durable event log or restart recovery; approvals and runs live in memory.
- Credential broker and egress proxy exist only as policy and redaction contracts.
- No OS sandbox.
- No web or messenger approval clients. Mobile approvals go through the companion PWA against the desktop app.
