# Debugging

Lumen includes Debug Adapter Protocol (DAP) sessions. `/debug` is the full debug panel with breakpoints, stack frames, variables, and evaluation. `/dap` starts an adapter with a handshake and event log.

## Debug adapters

| Adapter | Command | `type` values | Extensions |
| --- | --- | --- | --- |
| `lldb-dap` | `lldb-dap` | `lldb-dap`, `lldb`, `cppdbg` | rs, c, cc, cpp, cxx, m, mm, swift, zig |
| `codelldb` | `codelldb --port <port>` | `codelldb` | — |
| `debugpy` | `python3 -m debugpy.adapter --port <port>` | `python`, `debugpy` | py, pyw |
| `dlv` | `dlv dap --listen=127.0.0.1:<port>` | `go`, `dlv`, `delve` | go |
| `node` | `js-debug-adapter <port>` | `node`, `pwa-node`, `node-terminal`, `chrome`, `pwa-chrome` | js, mjs, cjs, ts, tsx, jsx |

Adapters are discovered on `PATH`. Running `/debug` with no arguments lists installed adapters and usage.

## Start a session

```text
/debug                              toggle the panel and show usage
/debug configs                      list launch configurations
/debug run [name]                   run a configuration or compound
/debug <adapter> <program> [args]   launch a program through an adapter
/debug attach <adapter> <pid|host:port>
```

### launch.json

Lumen reads `.lumen/launch.json` first, then `.vscode/launch.json`. Comments (`//`, `/* */`) and trailing commas are allowed.

```json
{
  "version": "0.2.0",
  "configurations": [
    {
      "name": "debug target",
      "type": "lldb-dap",
      "request": "launch",
      "program": "${workspaceFolder}/target/debug/app",
      "args": ["--verbose"],
      "cwd": "${workspaceFolder}",
      "preLaunchTask": "build"
    }
  ],
  "compounds": [
    {
      "name": "api and worker",
      "configurations": ["debug target"],
      "preLaunchTask": "build"
    }
  ]
}
```

- Variable substitution covers `${workspaceFolder}`, `${workspaceFolderBasename}`, `${cwd}`, `${file}`, `${relativeFile}`, `${fileBasename}`, `${fileBasenameNoExtension}`, `${fileExtname}`, and `${env:NAME}`. Unknown names stay as written.
- `cwd` also applies to the adapter `launch` request.
- `preLaunchTask` matches `tasks[].label` in `.lumen/tasks.json` (fallback `.vscode/tasks.json`) and runs in the terminal first.
- Task and `runInTerminal` lines follow the terminal's shell: POSIX quoting for `sh`-like shells, and `cmd` or PowerShell syntax on Windows. In `cmd` and PowerShell, variables from `env` stay set in that terminal.
- `compounds` start several configurations under one name.
- Child sessions started by `startDebugging` reverse requests are tracked.

## Session controls

| Command | Effect |
| --- | --- |
| `/debug break <file:line>` or `/debug b …` | Set a line breakpoint |
| `/debug fbreak <function>` | Set a function breakpoint |
| `/debug exception <filter>` | Set an exception breakpoint |
| `/debug watch <expr>` / `/debug unwatch <expr>` | Add or remove a watch expression |
| `/debug clear` | Remove all breakpoints |
| `/debug continue` (`c`) | Continue |
| `/debug next` (`n`, `over`) | Step over |
| `/debug in` (`step`, `stepin`) | Step in |
| `/debug out` (`stepout`) | Step out |
| `/debug pause` | Pause |
| `/debug stop` / `restart` | Stop or restart the session |
| `/debug disconnect` / `detach` | Disconnect without killing the debuggee |
| `/debug eval <expr>` | Evaluate an expression |
| `/debug thread <id>` / `/debug frame <n>` | Select a thread or frame |
| `/debug panel` | Toggle the debug panel |

Function keys work while an editor is open or a debug session or panel is visible.

| Key | Effect |
| --- | --- |
| `F5` | Continue |
| `Shift+F5` | Stop |
| `F9` | Toggle breakpoint at caret |
| `F10` | Step over |
| `F11` | Step in |
| `Shift+F11` | Step out |

## Lightweight `/dap` session

```text
/dap                                  available adapters and recent events
/dap <adapter> <program> [args]       initialize/launch/configurationDone handshake
/dap stop                             terminate the adapter
```

`/dap` reports `stopped`, `output`, and `terminated` events with a recent log. Use `/debug` when you need breakpoints and variables.

Breakpoints and watch expressions persist in `debug-state.json` in the data directory.

## Related pages

- [Editor and Vim](editor-vim.md)
- [LSP](lsp.md)
- [File formats and data layout](../reference/file-formats.md)
- [Documentation index](../README.md)
