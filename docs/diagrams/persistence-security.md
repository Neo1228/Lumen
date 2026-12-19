# Persistence and security diagrams

## Store and recovery log

```mermaid
flowchart TB
  ST["State"] -->|"save(), 400ms debounce"| SW["save_worker slot"]
  SW -->|"sessions.lock (max 5s)"| W["Writer thread"]
  W --> SJ["sessions.json<br/>schema v4<br/>atomic replace"]
  W --> SL["sessions.log.jsonl<br/>checkpoint + delta"]
  W --> CS["companion-state.json"]
  W -->|"re-encode changed sessions only"| CACHE["Per-session JSON cache"]
  CACHE --> SJ
  SJ -->|"parse up to 8 MiB"| LOAD["Load"]
  SJ -->|"stream above 8 MiB"| LOAD
  SL -->|"store corrupt or missing"| REC["Recover"]
  SJ -. corrupt .-> CORRUPT["sessions.json.corrupt.*"]
  REC --> ST
  ST -->|"2,000+ messages, 120s idle"| COLD["transcripts/<pid>/ spill"]
  COLD -->|"select, change, merge"| ST
```

## File map

```mermaid
flowchart LR
  subgraph Data["<data dir>"]
    A["sessions.json"]
    B["sessions.log.jsonl"]
    C["sessions.lock"]
    D["draft.json"]
    E["preferences.json"]
    F["keybindings.json"]
    G["workspace-trust.json"]
    H["mcp.json"]
    I["automations.json, runs.jsonl"]
    J["projects.json"]
    K["plugin-state.json"]
    L["companion-state.json"]
    M["serve.lock"]
    N["transcripts/<pid>/"]
    O["exports/"]
  end
  subgraph WS["Workspace"]
    P[".lumen/hooks.json"]
    Q[".lumen/mcp.json"]
    R[".lumen/plugins/<name>/lumen-plugin.json"]
    S[".lumen/notes/"]
    T[".lumen/launch.json, tasks.json"]
    U[".worktreeinclude"]
  end
  subgraph Cache["Cache"]
    V["font-scan-v1.tsv"]
  end
```

## Trust gates

```mermaid
flowchart TD
  F["Workspace config<br/>.lumen/hooks.json, mcp.json"] --> H["Canonical path + content SHA-256"]
  H --> G{"workspace-trust.json<br/>grant matches?"}
  G -->|"yes"| R["Return verified bytes and parse"]
  G -->|"missing or changed"| P["Pending: show to user"]
  P -->|"trust"| G
  P -->|"untrust or decline"| X["Do not run"]
  PL["lumen-plugin.json"] --> PH["Manifest + directory (+ repo path) hash"]
  PH --> PG{"plugin-state.json<br/>trusted and enabled?"}
  PG -->|"yes"| RUN["Contribute commands, hooks, MCP"]
  PG -->|"no"| X2["Do not load"]
```

## Tool approval boundary

```mermaid
flowchart LR
  AG["Agent"] --> POL["Policy engine<br/>default deny"]
  POL -->|"Ask, Build mutating tools"| CARD["Approval card"]
  CARD -->|"approve"| SB["Sandbox scope check"]
  CARD -->|"deny"| DENY["Record denial"]
  POL -->|"Allow, read"| SB
  POL -->|"Deny"| DENY
  SB -->|"pass"| EXEC["Execute"]
  SB -->|"out of scope"| DENY
```

## Companion server boundary

```mermaid
flowchart TB
  P["Phone or browser"] -->|"HTTPS (proxy)"| PRX["Reverse proxy<br/>keep Host, X-Forwarded-Proto"]
  PRX --> SRV["lumen companion / lumen serve<br/>default 127.0.0.1:7341"]
  SRV --> AUTH{"Same origin + device cookie"}
  AUTH -->|"none"| PAIR["POST /api/pair<br/>one-time code (JSON)"]
  PAIR --> TOK["Issue token<br/>store only SHA-256 hash"]
  AUTH -->|"valid"| API["Snapshot, reply, approval"]
  SRV -. "non-loopback bind" .-> TLS["HTTPS with local CA<br/>(--insecure-http for plain)"]
  SRV --> LOCK["serve.lock (serve only)"]
```

Related: [../architecture/persistence.md](../architecture/persistence.md), [../architecture/security.md](../architecture/security.md), [../architecture/companion-tls.md](../architecture/companion-tls.md).
