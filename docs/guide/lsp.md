# LSP

When you open a file, Lumen finds a matching language server on `PATH` and in common install locations, then starts it automatically. Only the desktop app enables automatic startup; headless CLI runs never start servers on their own.

A server that lies in the project (`node_modules/.bin`) is not started by itself: an agent's command could have written it. A line above the editor names it. **Allow** starts it and remembers this version; when it or its package changes, Lumen asks again. The line also says what access it gets: the sandbox, when that is on for it, or all the access you have. For a Python environment the answer does not cover the packages installed in it. The same line asks about a formatter, a debug adapter and a notebook's Python of the project. **Settings → Privacy → Forget workspace trust** takes every answer back.

While the [command sandbox](agent-chat.md#command-sandbox) is on, servers run in it. They read the project and write only its build folders (`target` of Cargo and Maven, `build` and `.gradle` of Gradle, `node_modules/.cache`, `.mypy_cache` and the like), when those exist, and a private temporary folder. At **No network** they have no network. When a server needs to write something else, such as a missing `Cargo.lock` or a generated file, a line above the editor names it once. **Allow** opens that file, or everything in that folder, for this server in this project and starts it again. It lasts until **Forget workspace trust**. At most 8 such questions are asked; the rest stays closed. Files that programs start from, such as `.git` and `.envrc`, cannot be allowed.

In the sandbox, servers and the compiler check read the package caches in your home folder but cannot write them: a program of the project could otherwise change code that your other projects build. Lumen downloads what is missing instead:

- **Rust and Go:** when a project opens or its lock file changes, Lumen looks whether anything is missing and runs `cargo fetch` or `go mod download`. A line above the editor says so, with **Cancel**. The server then starts again. It ends after 10 minutes.
- Settings of the project are not used for this: no `.cargo/config.toml`, no `rust-toolchain.toml`, no other Go toolchain, no Go module that only git can fetch. Where one is needed, or a registry needs a sign-in, the line names the command. Run it once in a terminal.
- **No network:** nothing is downloaded, and the line names the command.
- **Other languages:** install the dependencies in a terminal, as before (`npm install`, `pip install`, a Gradle or Maven build). When a server is refused a write outside the project, a line names the path once.

## Built-in server discovery

When several servers match one language, the upper entry is preferred. `rust-analyzer` is probed with `--version` before use.

| Language | Server command | Install |
| --- | --- | --- |
| Rust | `rust-analyzer` | `rustup component add rust-analyzer` |
| TypeScript/JavaScript | `typescript-language-server --stdio` | `npm install -g typescript typescript-language-server` |
| TypeScript/JavaScript (alternative) | `vtsls --stdio` | `npm install -g @vtsls/language-server` |
| Python | `pyright-langserver --stdio` | `npm install -g pyright` |
| Python (alternative) | `basedpyright-langserver --stdio` | `pip install basedpyright` |
| Python (alternative) | `pylsp` | `pip install python-lsp-server` |
| Go | `gopls` | `go install golang.org/x/tools/gopls@latest` |
| C/C++ | `clangd` | System LLVM packages |
| JSON/JSONC | `vscode-json-language-server --stdio` | `npm install -g vscode-langservers-extracted` |
| HTML | `vscode-html-language-server --stdio` | `npm install -g vscode-langservers-extracted` |
| CSS/SCSS/Less | `vscode-css-language-server --stdio` | `npm install -g vscode-langservers-extracted` |
| YAML | `yaml-language-server --stdio` | `npm install -g yaml-language-server` |
| TOML | `taplo lsp stdio` | `cargo install taplo-cli --locked --features lsp` |
| Markdown | `marksman server` | `brew install marksman` |
| Shell | `bash-language-server start` | `npm install -g bash-language-server` |
| Dockerfile | `docker-langserver --stdio` | `npm install -g dockerfile-language-server-nodejs` |
| Lua | `lua-language-server` | `brew install lua-language-server` |
| Zig | `zls` | `brew install zls` |
| Java | `jdtls` | `brew install jdtls` |
| Kotlin | `kotlin-language-server` | `brew install kotlin-language-server` |
| Swift | `sourcekit-lsp` | Xcode or Swift toolchain |
| Ruby | `solargraph stdio` | `gem install solargraph` |
| PHP | `intelephense --stdio` | `npm install -g intelephense` |
| C# | `csharp-ls` | `dotnet tool install -g csharp-ls` |

Start any other server directly with `/lsp <server command>`.

## Commands

```text
/lsp                              current session state and diagnostic count
/lsp servers                      running server names
/lsp restart                      restart the server
/lsp stop                         stop the server and clear diagnostics
/lsp diagnostics                  list diagnostics
/lsp hover                        hover information
/lsp definition                   go to definition
/lsp references                   find references
/lsp implementation               find implementations
/lsp type                         type definition
/lsp outline                      document symbol outline
/lsp symbols <query>              workspace symbol search
/lsp actions                      code actions
/lsp signature                    signature help
/lsp rename <name>                rename symbol
/lsp format                       format with the server
/lsp start                        resume automatic startup
/lsp <server command>             start a server directly
```

Aliases include `/lsp status`, `/lsp problems`, `/lsp def`, `/lsp references`, `/lsp type`, `/lsp fix`, and `/lsp sig`.

## Diagnostics

- Language-server diagnostics appear in the problem list and editor/viewer markers.
- `/diagnostics [path]` (alias `/diag`) runs bounded `cargo check --message-format=json` in the background and parses compiler messages. It applies to Rust workspaces. When the check itself fails or takes longer than 20 seconds, the first lines of what it said are shown instead of "no diagnostics".
- Edits mark diagnostics stale and trigger a refresh.
- After the built-in agent edits a file that a running server covers, new errors are appended to the tool result when the server answers within about a second. The turn waits at most 1.5 s, and stops waiting for a server after three silent timeouts until it publishes again; no server is started for it, and agents with their own CLI are not affected.
- The viewer header shows the count as `N diag`.

## Behavior and limits

- The LSP client keeps stdio servers as persistent sessions and restarts them with backoff after a crash.
- Edits reach the server as incremental changes. `\r\n`, `\r` and `\n` each end a line in the positions exchanged with it.
- Formatting uses the LSP server when it supports formatting, then falls back to the external formatter.
- Debugging is a separate DAP session. See [Debugging](debugging.md).
- The JSON and YAML servers download no schemas: not from `$schema`, not from a schema catalog. Turn on **Settings → Editor → Download JSON and YAML schemas** to allow it. Schemas in local files work either way.

## Related pages

- [Editor and Vim](editor-vim.md)
- [Debugging](debugging.md)
- [Environment variables](../reference/environment.md)
- [Documentation index](../README.md)
