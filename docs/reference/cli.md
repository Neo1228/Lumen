# CLI reference

The `lumen` binary opens the desktop app when no subcommand is given. Subcommands come from the command table in `crates/lumen-cli/src/cli/spec.rs`; `--help`, shell completions, and argument parsing all read that table.

## Global behavior

```text
Usage: lumen [command] [flags]
```

| Rule | Behavior |
| --- | --- |
| Flags | `--flag value`, `--flag=value`, short forms such as `-w DIR`. `--` ends flag parsing |
| Unknown flag | Usage error (`error: invalid_argument: ...`) and exit code 2 |
| Exit codes | `0` success, `1` command ran and failed or answer was an error, `2` usage error |
| JSON output | With `--json`, success and errors are one JSON document on stdout. Errors have `{"error":{"code":...,"message":...}}` |
| Error format | `lumen: error: <code>: <message>` on stderr |
| No command | Opens the desktop app |
| Completions | `lumen completions bash`, `zsh`, or `fish` |

## Commands

| Command | Aliases | Summary |
| --- | --- | --- |
| `status [--json]` | — | Provider, model, and session summary |
| `sessions [--json]` | `ls` | List saved sessions |
| `ask [flags] <prompt>` | `run`, `send` | Run one prompt headlessly and print the answer |
| `session send [flags] <prompt>` | — | Queue a prompt for the running desktop app |
| `file open [flags] <path>` | — | Read a workspace file and queue it for the desktop app |
| `worktree list [flags]` | — | List Git worktrees |
| `worktree create [flags]` | — | Create a Git worktree next to the repository |
| `worktree remove [flags]` | — | Remove a linked Git worktree |
| `remote [flags]` | — | Serve an SSH session REPL |
| `companion [flags]` | — | Serve the companion web app over HTTP |
| `serve [flags]` | — | Run the headless daemon with agent runs, queues, and the companion server |
| `completions <bash\|zsh\|fish>` | — | Print a shell completion script |
| `help` | `--help`, `-h` | Show help |

## Flags by command

### `status`, `sessions`

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | — | Machine-readable output on stdout |

`sessions --json` returns an array of objects with `index`, `id`, `parent_id`, `title`, `messages`, and `updated`.

### `ask`

```text
lumen ask [--workspace DIR] [--new] [--approvals auto|deny] [--json] <prompt>
```

| Flag | Value | Description |
| --- | --- | --- |
| `-w`, `--workspace` | `DIR` | Workspace directory. Must exist |
| `--new` | — | Start a new session for this prompt |
| `--approvals` | `auto\|deny` | `deny` (default) refuses mutating tools; `auto` allows every tool call. `ask` is rejected headlessly |
| `--json` | — | Machine-readable output on stdout |

- `lumen ask` runs a headless state with external polling disabled and session-only persistence. It does not inherit the desktop approval policy.
- The prompt is passed to the model as text. `!cmd` and `/cmd` lines are not executed as shell or app commands.
- Wall-clock limit is 300 seconds. Exit code 1 applies when the answer is an error or empty.
- The prompt can begin with `-` after `--`.

### `session send`, `file open`

| Flag | Value | Description |
| --- | --- | --- |
| `-w`, `--workspace` | `DIR` | Workspace directory |
| `--json` | — | Machine-readable output on stdout |

- `session send <prompt>` writes a request to `cli-queue.json` in the data directory. The running desktop app or `lumen serve` consumes it. With `--json` the output contains `queued`, `file`, `prompt`, and `workspace`.
- `file open <path>` resolves the path inside the workspace (or current directory when `--workspace` is omitted), refuses paths outside the workspace, non-regular files, and files over 512 KiB, then queues the file content for the desktop app.

### `worktree`

| Subcommand | Flags | Description |
| --- | --- | --- |
| `worktree list` | `--repo PATH`, `--json` | List Git worktrees as porcelain entries |
| `worktree create` | `--repo PATH`, `--name NAME`, `--branch B`, `--base REF`, `--json` | Create a worktree next to the repository. Default branch is the name; base is the start point |
| `worktree remove` | `--repo PATH`, `--name NAME`, `--path DIR`, `--delete-branch`, `-f`/`--force`, `--json` | Remove a linked worktree. `--force` allows removal with local changes |

`--repo` defaults to the current directory. `worktree create` also copies `.worktreeinclude` entries. Invalid branch names, existing destinations, and Git failures exit with code 1; bad arguments exit with code 2.

### `remote`

```text
lumen remote [--bind ADDR] [--workspace DIR] [--show-password]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b`, `--bind` | `ADDR` | Listen address (default `127.0.0.1:2222`) |
| `-w`, `--workspace` | `DIR` | Workspace directory. Must exist |
| `--show-password` | — | Print the generated login password once |

Default builds include the `ssh` feature. Without it, `lumen remote` exits 2 with a feature message. See [Remote, serve, and companion](../guide/remote-companion.md).

### `companion`

```text
lumen companion [--bind ADDR] [--workspace DIR] [--insecure-http] [--tls-proxy]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b`, `--bind` | `ADDR` | Listen address (default `127.0.0.1:7341`) |
| `-w`, `--workspace` | `DIR` | Workspace directory |
| `--insecure-http` | — | Allow plain HTTP on a non-loopback address |
| `--tls-proxy` | — | An HTTPS reverse proxy ends TLS; the device cookie is `Secure` |

A non-loopback bind without `--insecure-http` exits 2.

### `serve`

```text
lumen serve [--bind ADDR] [--workspace DIR] [--approvals ask|auto|deny] [--insecure-http] [--tls-proxy]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b`, `--bind` | `ADDR` | Listen address (default `127.0.0.1:7341`) |
| `-w`, `--workspace` | `DIR` | Workspace directory |
| `--approvals` | `ask\|auto\|deny` | Tool approvals (default `ask`: a paired device answers) |
| `--insecure-http` | — | Allow plain HTTP on a non-loopback address |
| `--tls-proxy` | — | An HTTPS reverse proxy ends TLS |

The daemon holds `serve.lock` in the data directory; only one daemon runs per data directory. It is a full writer of the data directory, so run it instead of the desktop app.

### `completions`

```text
lumen completions <bash|zsh|fish>
```

Prints a completion script generated from the command table. Source it from your shell profile or write it to the shell's completion directory. An unknown shell exits 2.

## Desktop and headless flags

When no subcommand is present, the application host adds its own flags.

| Flag | Value | Effect |
| --- | --- | --- |
| `--snap PATH` | file path | Render the runtime scene to an offscreen texture and write PNG |
| `--tree [PATH]` | optional file path | Print or write element tree, layout rects, keys, roles, labels, handlers |
| `--a11y` | — | Print deterministic accessibility tree |
| `--script FILE` | JSON file | Replay `click`, `wait`, `frames`, and `snap` events on a virtual clock |
| `--scene NAME` | scene name | Apply a named state modifier before rendering |
| `--size WxH` | logical size | Set viewport size. Each side is bounded after scaling to 16,384 device pixels |
| `--scale N` | number | Snapshot scale (default 1) |
| `--at SECONDS` | number | Advance animation clock before snapshot (maximum 86,400) |
| `--window` | — | Open a native window (default) |
| `-h`, `--help` | — | Print CLI subcommands, then framework flags |

Headless mode (`--snap`, `--tree`, `--script`, `--a11y`, `--help`) needs no display server.

## Related pages

- [Install and build](../getting-started/install.md)
- [Sessions and history](../guide/sessions.md)
- [Workspaces and worktrees](../guide/workspaces-worktrees.md)
- [Remote, serve, and companion](../guide/remote-companion.md)
- [Environment variables](environment.md)
