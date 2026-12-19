# Testing and gate diagrams

## Quality gate

```mermaid
flowchart LR
  DEV["Change"] --> FMT["cargo fmt --check"]
  DEV --> CLIPPY["clippy -D warnings"]
  CLIPPY --> TEST["nextest (profile)"]
  TEST --> DOC["cargo test --doc"]
  DOC --> MACHETE["cargo machete"]
  MACHETE --> DENY["cargo deny"]
  DENY --> GATE["scripts/check.sh --gate"]
  GATE --> PIXEL["112-scene pixel / normalized tree"]
  CLIPPY --> RD["RUSTDOCFLAGS=-D warnings cargo doc"]
  TEST --> JUNIT["JUnit artifact"]
```

## Test layers

```mermaid
flowchart TB
  U["Unit and module tests<br/>no tokio, top-level functions"] --> I["Integration and contract tests<br/>golden, oracle, corpus"]
  I --> P["Pixel gate<br/>all scenes at 2x"]
  I --> S["Soak and leak tests<br/>10k ticks"]
  I --> F["Fuzz-style and boundary tests<br/>seeded random, adversarial input"]
  P --> O["Opt-in real tools<br/>rust-analyzer, lldb-dap, debugpy, Chrome, vim/less/top"]
  S --> O
  F --> O
```

## CI jobs

```mermaid
flowchart LR
  PR["push / pull_request"] --> FMT["fmt (Ubuntu)"]
  PR --> CL["clippy (Ubuntu)"]
  PR --> NX["nextest (macOS + Ubuntu)"]
  PR --> DOC["doc (Ubuntu)"]
  PR --> MC["machete (Ubuntu)"]
  PR --> DN["deny (Ubuntu)"]
  SCHED["Nightly schedule"] --> FH["flaky-hunt, 15 runs (Ubuntu)"]
  MAN["workflow_dispatch"] --> PG["pixel-gate (macOS, opt-in)"]
  MAN --> RT["real-tools (macOS, opt-in)"]
  MAN --> FH
```

## nextest profiles

```mermaid
stateDiagram-v2
  [*] --> default: local
  [*] --> ci: $CI set
  [*] --> flaky_hunt: --flaky N / nightly
  default --> ci: NEXTEST_PROFILE=ci
  ci --> flaky_hunt: --profile flaky-hunt
  note right of default: kill at 90s, retries 0
  note right of ci: kill at 180s, 1s leak fails, JUnit
  note right of flaky_hunt: retries 3, pass on retry fails
```

Related: [../development/testing.md](../development/testing.md), [../development/quality-gates.md](../development/quality-gates.md), [../architecture/performance.md](../architecture/performance.md).
