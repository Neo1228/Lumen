# Architecture

Lumen is a native, GPU-rendered coding-agent workspace written in Rust. It runs on its own retained UI framework, and the same application state also runs headlessly for snapshots, accessibility trees and the CLI.

## Layers

Dependencies point strictly downward.

```mermaid
flowchart TB
  APP["apps/lumen (desktop app)"] --> FW["UI framework<br/>framework, ui, render, input"]
  APP --> ST["lumen-state (application state)"]
  APP --> CLI["lumen-cli (headless commands)"]
  CLI --> ST
  ST --> DOM["Domain crates<br/>core, terminal, editor, workspace, integrations, provider,<br/>i18n, git, store, keymap, dictation, agent-status"]
  DOM --> COMMON["lumen-common"]
```

The full graph and each crate's job are in [Crate layout](crates.md).

## Rules that shape the code

- **State owns behaviour.** `lumen-state` has no window or GPU dependency. The view reads borrowed data and calls intent methods; it never mutates fields.
- **The UI thread never blocks.** Slow work runs on workers and is polled through one job registry ([Threading](threading.md)).
- **Writes are atomic and private** where they hold user data ([Persistence](persistence.md)).
- **Untrusted input is gated.** Workspace hooks, MCP servers and repository scripts need explicit trust ([Security](security.md)).
- `unsafe_code` is forbidden in the workspace.

## Where to start reading

| To understand | Read |
| --- | --- |
| How a keystroke becomes pixels, and how a chat turn and approval run | [Data flow](data-flow.md) |
| Crates and layering | [Crate layout](crates.md) |
| Elements, layout, renderer, text input | [UI framework](framework.md) |
| Workers, jobs, processes | [Threading and jobs](threading.md) |
| Session store and settings files | [Persistence](persistence.md) |
| Trust, approvals, sandboxing | [Security model](security.md) |
| Which code decides a tool call | [Tool-call policy](policy.md) |
| Adding a provider, agent, connector or pane | [Extending](extending.md) |
| The phone web app over TLS | [Companion TLS](companion-tls.md) |

Reference tables for [environment variables](../reference/environment.md), [file formats](../reference/file-formats.md) and [settings](../reference/settings.md) live under `docs/reference/`.
