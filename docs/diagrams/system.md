# System diagrams

## Layers

```mermaid
flowchart TB
  subgraph Process["Single process (lumen)"]
    subgraph App["Application"]
      MAIN["main.rs<br/>CLI dispatch, AppSpec wiring"]
      VIEW["view/<br/>read views → El"]
    end
    subgraph State["State"]
      ST["lumen-state::State"]
      JOBS["JobSlot registry"]
      PERSIST["persist/"]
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
    subgraph Frames["UI framework"]
      FW["lumen-framework<br/>window host, accessibility, IME"]
      UI["lumen-ui<br/>runtime, layout, scene"]
      REN["lumen-render<br/>wgpu, text"]
      IN["lumen-input<br/>contracts"]
    end
  end
  subgraph External["External"]
    WG["Session store<br/>sessions.json"]
    SHELL["PTY shell"]
    LSP["LSP and DAP servers"]
    MODEL["OpenGateway, CLI, Ollama"]
    BROWSER["Chrome DevTools Protocol"]
    PHONE["Companion PWA, SSH clients"]
  end

  MAIN --> FW
  MAIN --> ST
  FW --> UI & REN & IN
  MAIN --> VIEW --> UI
  VIEW --> ST
  ST --> CORE & TERM & EDIT & WS & INT & COMP & PROV
  ST --> JOBS --> ST
  ST --> PERSIST --> WG
  ST -.->|"worker threads"| SHELL & LSP & MODEL & BROWSER & PHONE
```

## Window host data path

```mermaid
sequenceDiagram
  participant OS as OS events
  participant FW as lumen-framework
  participant ST as State
  participant V as view
  participant UI as Runtime
  participant R as Renderer
  OS->>FW: input, IME, resize, drop
  FW->>ST: AppSpec callbacks
  FW->>ST: tick()
  ST-->>FW: dirty / idle_poll / wants_frames
  FW->>V: view(&State, &mut Cx)
  V-->>UI: El
  UI->>UI: layout, springs, hits, Scene
  UI-->>R: Scene
  R->>OS: present surface or read PNG
```

## Application shell

```mermaid
flowchart LR
  RAIL["App rail 40px"] --> SIDE["Sidebar 280px<br/>sessions, agents"]
  SIDE --> CENTER["Center<br/>header 36px, tabs, chat/settings/inbox/terminal"]
  CENTER --> INSP["Inspector 350px<br/>files, viewer, diff, notes"]
  CENTER --> STATUS["Status bar 23px"]
  RAIL --> STATUS
```

Related: [../architecture/overview.md](../architecture/overview.md), [../architecture/data-flow.md](../architecture/data-flow.md).
