# Data flow diagrams

## Input to screen

```mermaid
flowchart LR
  A["Keys, pointer, wheel, IME, resize, drop"] --> B["lumen-framework<br/>AppSpec callbacks"]
  B --> C["lumen-state<br/>intent methods"]
  C --> D["save() debounce<br/>spawn_task()"]
  B --> E["State::tick<br/>JobSlot polling"]
  E --> C
  C --> F["view<br/>El tree"]
  F --> G["Runtime commit/frame<br/>layout, springs, hits"]
  G --> H["Scene"]
  H --> I["Renderer<br/>wgpu, glyph atlas"]
  I --> J["Present surface / PNG"]
```

## Chat turn

```mermaid
sequenceDiagram
  participant U as User
  participant S as State
  participant P as lumen-provider
  participant N as Network, CLI, local
  participant T as Tools and approval
  participant D as persist
  U->>S: send
  S->>D: save() request
  S->>P: start stream (worker)
  P->>N: request
  N-->>P: deltas, tools, usage
  P-->>S: ChatEvent (bound 512)
  S->>T: policy and approval on tool calls
  T-->>S: result
  S->>P: pass result into next turn
  S->>D: save and log delta on completion
```

## Tool approval

```mermaid
stateDiagram-v2
  [*] --> PolicyEval
  PolicyEval --> Denied: Deny
  PolicyEval --> AwaitingApproval: Ask
  PolicyEval --> ScopeCheck: Allow
  AwaitingApproval --> ScopeCheck: approved
  AwaitingApproval --> Denied: denied or stopped
  ScopeCheck --> Executed: pass
  ScopeCheck --> Denied: out of scope
  Executed --> Recorded
  Denied --> Recorded
  Recorded --> [*]
```

## Background command

```mermaid
flowchart LR
  CMD["/run, /git, forge, browser"] --> V["Validate"]
  V --> SPAWN["spawn_task<br/>MAX_TASKS 16"]
  SPAWN --> W["Worker thread"]
  W --> RX["Result channel"]
  RX --> TICK["tick tasks slot"]
  TICK --> DONE["Report to issuing session and workspace"]
```

Related: [../architecture/data-flow.md](../architecture/data-flow.md).
