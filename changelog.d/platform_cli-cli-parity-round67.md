section: Fixed

- CLI help and JSON errors now match the reference contract: per-command help lists `--help` and `--json` in `Options:`, unknown commands print `Unknown command: <word>` with `Next step: Did you mean: lumen ...` and structured `suggestions`/`nextSteps` in `--json`, unknown flags print `Unknown flag --name for command: <cmd>` with `validFlags`/`suggestions`/`nextSteps`, and `help <unknown>` prints the unknown block plus root help and exits 1.
- `status` text and `--json` use the reference `CliStatusResult` shape (`target`, `app`, `runtime`, `graph`), print `runtimeConnectionState`, report `pid: none`/`runtimeId: none`, and the text form exits 1 while the runtime is down. `status --json` uses the `local-status` envelope with `_meta.runtimeId: "none"` offline.
