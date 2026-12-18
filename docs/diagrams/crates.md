# Crate dependency diagrams

Workspace-internal edges only, from `cargo metadata --offline --no-deps --format-version 1`. Dev and build dependencies are omitted.

```mermaid
flowchart BT
  subgraph Leaves["Neutral leaves"]
    COMMON["lumen-common"]
    INPUT["lumen-input"]
    ACORE["lumen-agent-core"]
    REMOTE["lumen-remote"]
  end
  subgraph Agent["Agent platform"]
    APOL["lumen-agent-policy"]
    ART["lumen-agent-runtime"]
  end
  subgraph UI["UI framework"]
    UIK["lumen-ui"]
    REN["lumen-render"]
    FW["lumen-framework"]
  end
  subgraph Domain["Domain"]
    CORE["lumen-core"]
    TERM["lumen-terminal"]
    EDIT["lumen-editor"]
    WS["lumen-workspace"]
    INT["lumen-integrations"]
    COMP["lumen-companion"]
    PROV["lumen-provider"]
  end
  subgraph Top["State and hosts"]
    ST["lumen-state"]
    CLI["lumen-cli"]
  end
  subgraph Apps["Applications"]
    APP["lumen"]
    CON["lumen-agent-console"]
  end

  APOL --> ACORE
  ART --> ACORE & APOL
  UIK --> INPUT
  REN --> INPUT & UIK
  FW --> INPUT & REN & UIK
  CORE --> COMMON
  TERM --> CORE
  EDIT --> CORE
  WS --> COMMON & CORE & EDIT
  INT --> COMMON & CORE
  COMP --> CORE
  PROV --> COMMON
  ST --> COMMON & COMP & CORE & EDIT & INPUT & INT & PROV & TERM & WS
  CLI --> COMP & CORE & PROV & ST & WS
  CLI -. "feature ssh" .-> REMOTE
  APP --> CLI & CORE & FW & INT & PROV & ST & TERM
  CON --> ACORE & ART & REN & UIK
```

## Layer view

```mermaid
flowchart LR
  subgraph L0["Common and input"]
    A1["lumen-common"]
    A2["lumen-input"]
  end
  subgraph L1["Domain"]
    B1["lumen-core"]
    B2["lumen-terminal"]
    B3["lumen-editor"]
    B4["lumen-workspace"]
    B5["lumen-integrations"]
    B6["lumen-companion"]
    B7["lumen-provider"]
  end
  subgraph L2["UI"]
    C1["lumen-ui"]
    C2["lumen-render"]
    C3["lumen-framework"]
  end
  subgraph L3["State"]
    D1["lumen-state"]
    D2["lumen-cli"]
  end
  subgraph L4["Apps"]
    E1["lumen"]
    E2["lumen-agent-console"]
  end
  L0 --> L1 --> L3 --> L4
  L0 --> L2 --> L4
```

Related: [../architecture/crates.md](../architecture/crates.md).
