# Architecture

Lumen is a native, GPU-rendered coding-agent workspace written in Rust. It runs on its own retained UI framework and is split into an application layer, an agent runtime, and focused domain crates for the editor, terminal, workspace, services, and providers.

## Documentation map

| Document | Contents |
| --- | --- |
| [overview.md](overview.md) | Layers, application shell, key paths at a glance |
| [crates.md](crates.md) | Crate responsibilities, dependency graph, layering rules |
| [data-flow.md](data-flow.md) | Input → state → view → scene → render, chat turns, tool approval |
| [framework.md](framework.md) | `lumen-ui`, `lumen-render`, `lumen-framework` runtime |
| [threading.md](threading.md) | UI thread, `JobSlot` registry, worker model, idle polling |
| [persistence.md](persistence.md) | Session store, cold transcripts, settings and credential files |
| [security.md](security.md) | Trust gates, approvals, path confinement, atomic private writes, pairing, loopback defaults |
| [accessibility-ime.md](accessibility-ime.md) | AccessKit tree, focus, text input, IME |
| [performance.md](performance.md) | Measured numbers and regression guards |
| [configuration.md](configuration.md) | Environment variables, paths, file formats, CLI, slash commands, keymap, settings |
| [agent-platform.md](agent-platform.md) | Secondary agent platform: policy, sandbox, console |
| [companion-tls.md](companion-tls.md) | Running the companion web app behind a TLS proxy |
| [../development/testing.md](../development/testing.md) | Test strategy and commands |
| [../development/quality-gates.md](../development/quality-gates.md) | Quality gates and CI |
| [../development/packaging.md](../development/packaging.md) | macOS, Linux and Windows packaging and release workflow |
| [../development/platforms.md](../development/platforms.md) | Platform support matrix |
| [../development/roadmap.md](../development/roadmap.md) | Open and unverified items |
| [../diagrams/README.md](../diagrams/README.md) | Mermaid diagram collection |

## Layers

```mermaid
flowchart TB
  subgraph App["Applications"]
    LUMEN["lumen (apps/lumen)"]
    CONSOLE["lumen-agent-console"]
  end
  subgraph State["State and coordination"]
    ST["lumen-state"]
    CLI["lumen-cli"]
  end
  subgraph Domain["Domain crates"]
    CORE["lumen-core"]
    TERM["lumen-terminal"]
    EDIT["lumen-editor"]
    WS["lumen-workspace"]
    INT["lumen-integrations"]
    COMP["lumen-companion"]
    PROV["lumen-provider"]
  end
  subgraph Agent["Agent platform"]
    ACORE["lumen-agent-core"]
    APOL["lumen-agent-policy"]
    ART["lumen-agent-runtime"]
  end
  subgraph UI["UI framework"]
    FW["lumen-framework"]
    UI["lumen-ui"]
    REN["lumen-render"]
    IN["lumen-input"]
  end
  COMMON["lumen-common"]
  REMOTE["lumen-remote"]

  LUMEN --> FW
  LUMEN --> ST
  LUMEN --> CLI
  CLI --> ST
  ST --> CORE & TERM & EDIT & WS & INT & COMP & PROV
  CORE --> COMMON
  PROV --> COMMON
  WS --> COMMON
  INT --> COMMON
  TERM & EDIT & WS & INT & COMP --> CORE
  FW --> UI & REN & IN
  REN --> UI
  UI --> IN
  CONSOLE --> ART & REN & UI
  ART --> APOL --> ACORE
  CLI -. optional ssh .-> REMOTE
```

## Boundary summary

| Layer | Crates | Responsibility |
| --- | --- | --- |
| Windowing, input, accessibility, IME | `lumen-framework` | winit window host, input events, AccessKit bridge, IME, headless CLI |
| Retained UI tree, layout, runtime | `lumen-ui` | No GPU or window dependency. Keyed `El` tree, layout, springs, hit testing, scene build |
| Renderer and text | `lumen-render` | Window-free wgpu instanced SDF renderer, glyph shaping and atlas, offscreen readback |
| Input contract | `lumen-input` | `KeyInput`, `Chord`, `PointerDown`, clipboard and text-measure traits |
| Application state | `lumen-state` | Owns `State`. The view and CLI read through borrowed views, getters, and intent methods |
| Domain | `lumen-core`, `-terminal`, `-editor`, `-workspace`, `-integrations`, `-companion`, `-provider` | Leaf crates composed by `State`; independent of the UI stack |
| Agent platform | `lumen-agent-core`, `-policy`, `-runtime` | Default-deny policy, sandbox scope checks, approvals, cost, trace |
| Remote | `lumen-remote` | russh SSH server, pulled in by the CLI `ssh` feature |
| Shared | `lumen-common` | Process helpers, `ToolStatus`, trust store, URL policy |

See [crates.md](crates.md) for the full dependency graph and [../diagrams/crates.md](../diagrams/crates.md) for the diagram.
