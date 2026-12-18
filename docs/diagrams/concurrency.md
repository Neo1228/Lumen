# Concurrency diagrams

## UI thread and workers

```mermaid
flowchart TB
  subgraph UI["UI thread (single owner)"]
    ST["State"]
    TICK["State::tick()"]
    JOBS["JOBS: JobSlot[39]"]
    VIEW["view() → commit → frame"]
    CONT["Continuation"]
  end
  subgraph Workers["Worker threads"]
    TASK["spawn_task (max 16)"]
    JOB["Job<T>"]
    SAVE["Store writer thread"]
    STREAM["provider, PTY, LSP, DAP, companion"]
  end
  subgraph IO["External"]
    FS["Files and git"]
    NET["HTTP, SSE, CDP"]
    PROC["Shells and child processes"]
  end
  ST --> TICK --> JOBS
  ST --> VIEW
  ST -->|"spawn_task / Job::spawn"| TASK & JOB & SAVE & STREAM
  TASK & JOB & STREAM --> FS & NET & PROC
  TASK & JOB & SAVE & STREAM -->|"mpsc / bounded channels"| JOBS
  JOBS --> CONT --> ST
```

## `JobSlot` registry

```mermaid
flowchart LR
  SLOT["JobSlot"] --> F["name"]
  SLOT --> C1["covers_fields"]
  SLOT --> C2["covers_polls"]
  SLOT --> P["pending: is_pending()"]
  SLOT --> POL["poll(&mut State) -> changed"]
  SLOT --> S["settle: bool"]
  TICK["State::tick"] -->|"poll in JOBS order"| POL
  HPI["has_pending_io"] -->|"is_pending"| P
  SBJ["settle_background_jobs(max)"] -->|"settle && pending"| POL
  IDLE["idle_poll_interval"] -->|"has_open_source"| HPI
```

## Slot groups

```mermaid
flowchart TB
  subgraph G1["Saving and files"]
    A1["workbench_save"]
    A2["save_worker"]
    A3["flush_save"]
    A4["autosave_draft"]
    A5["file_jobs"]
    A6["hydrate_cold"]
    A7["evict_cold"]
    A8["editor_disk"]
    A9["extensions_load"]
    A10["notes_save"]
  end
  subgraph G2["Input, UI, external"]
    B1["status_age"]
    B2["tooltip"]
    B3["approval_gate"]
    B4["settings_ui"]
    B5["nav"]
    B6["pet"]
    B7["external_queues"]
  end
  subgraph G3["Editor and search"]
    C1["format_job"]
    C2["lsp_job"]
    C3["debug"]
    C4["dap"]
    C5["quick_job"]
    C6["grep_job"]
    C7["search_panel"]
  end
  subgraph G4["Workspace, terminal, agents"]
    D1["automation_job"]
    D2["automations"]
    D3["workspace_info"]
    D4["scm"]
    D5["diff"]
    D6["terminal_restore"]
    D7["terminal_session"]
    D8["turn_events"]
    D9["agents"]
    D10["agent_launch"]
    D11["async_io"]
    D12["notes"]
    D13["tasks"]
    D14["hook_failures"]
    D15["keepawake"]
  end
```

## Idle polling states

```mermaid
stateDiagram-v2
  [*] --> Active
  Active --> Terminal40ms: visible terminal streaming
  Active --> Source180ms: open source present
  Source180ms --> Active: work arrives
  Terminal40ms --> Active: work arrives
  Source180ms --> Idle: source closes
  Idle --> Source180ms: work requested
  Idle --> Editing500ms: editor open
  Editing500ms --> Idle: editor closes
  Idle --> [*]: shutdown
```

Related: [../architecture/threading.md](../architecture/threading.md).
