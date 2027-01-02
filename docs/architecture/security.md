# Security model

## Principles

1. Fail closed: an unknown tool runs nothing, the built-in agent refuses a change nobody can approve, and an unreadable administrator policy blocks what it could restrict.
2. Explicit trust: repository files that run programs (hooks, MCP servers, plugins) require a user trust grant bound to the target path and content hash.
3. Private by default: secret files are 0600, the data directory is 0700, and writes are atomic.
4. Loopback by default: the companion server, daemon, and SSH server bind to local loopback unless explicitly opted out.
5. Credentials stay out of logs: API keys and tokens travel only in request headers and never appear in logs or `Debug` output.

## Trust gates

`lumen_common::trust` gates workspace hooks and MCP configuration.

| Target | File | Grant key |
| --- | --- | --- |
| Hooks | `.lumen/hooks.json` | `hooks:<canonical workspace path>` |
| Workspace MCP | `.lumen/mcp.json`, `mcp.json` | `mcp:<canonical workspace path>` |
| Repository settings | `.lumen/repo.json` | `repo-trust.json`, keyed by canonical repository root and file SHA-256 |

- Paths are canonical: symlinks and `..` are resolved. A look-alike path or a symlink to a trusted workspace gets no trust of its own.
- The grant stores the SHA-256 of the file contents. Editing the file (such as a `git pull` that changes a hook) revokes trust and prompts again.
- `read` returns the verified bytes, so parsing uses exactly what was trusted with no check-then-read race.
- Grants live in `<data dir>/workspace-trust.json`, mode 0600, rewritten atomically under a lock. Max 1 MiB, lock wait 3 s, stale lock 20 s.
- Manage with `/hooks trust|untrust` and `/mcp trust|untrust`. Default is `Ask`.
- `.lumen/repo.json` trust is separate: its setup script runs only after the user trusts the exact bytes from **Settings → Repository** or `lumen worktree trust --repo PATH`; edits withdraw the grant. Repository settings grants live in `<data dir>/repo-trust.json` (0600, atomic), keyed by the canonical repository root and bound to the SHA-256 of the file.

### Plugin trust

- `.lumen/plugins/<name>/lumen-plugin.json` or `<data dir>/plugins/<name>/`.
- Fingerprint: manifest SHA-256 plus the rest of the plugin directory, plus the repository path for repository plugins.
- Trust and enabling are separate. Only active plugins contribute command aliases, hooks, and MCP servers.
- The consent for a format-2 plugin that declares `on_pre_tool_use` names that ability. While it stands, a plugin that changed or disappeared refuses every call it would judge; a repository plugin of the same id does not hide it.
- Such a plugin that is not there to answer refuses the call; `onError: pass` covers only an answer that is none. It judges what an agent does through its tool calls. The limit is the user's own account: an unconfined agent in a terminal, a command while the sandbox is off, and any command on Windows without the sandbox helper run with the same rights as Lumen, and can change its files, end or replace its processes, and so get around the plugin.
- Manage with `/plugin trust|enable|disable|reload`.

## Tool approval

| Policy | Behavior |
| --- | --- |
| `ask` (default) | Per-call approval card for mutating tools such as writes and shell execution |
| `auto` | Mutating tools run without asking |
| `deny` | Mutating tools are denied |

- Switch with `/approvals auto|ask|deny`; the default is `ask` and the choice is stored.
- Modes: `Plan` (read and search only), `Build` (workspace tools), `Full` (unrestricted).
- `Stop` denies all pending approval requests.
- `lumen ask` is non-interactive and defaults to `--approvals deny`. `--approvals auto` allows every tool call for that invocation.
- When the sandbox refuses an approved call, the approval is recorded as `Denied` rather than consumed and left `AwaitingApproval` forever.
- Built-in `write_file`/`replace_in_file` perform an `expected_hash` optimistic concurrency check. Shell commands use a scrubbed environment, workspace cwd, 120 s default timeout (600 s maximum), and output caps. `.git` writes are blocked outside `Full`.

Which code decides each call, and the planned consolidation: [tool-call policy](policy.md).

## Command sandbox

`lumen_common::sandbox` confines agent-run shell commands at the level the user chooses. A new installation starts at Workspace on macOS and on Linux where `bwrap` works, and at Off elsewhere; an existing one keeps its choice. See the [user guide](../guide/agent-chat.md#command-sandbox) for levels and the per-system matrix.

### What holds on each system

| | macOS | Linux with `bwrap` | Windows with `wxc-exec.exe`: intended, not run with the real helper | No mechanism |
| --- | --- | --- | --- | --- |
| Enforced by | `/usr/bin/sandbox-exec`, a profile that denies by default | bubblewrap namespaces and a system call filter | Microsoft MXC process container. Lumen's trial: a command runs in it | Nothing |
| Files it reads | All of yours but the hidden ones | Same; `/tmp` and `/run` of other programs are not there | Same. The trial reads a hidden file | A chosen level refuses the command; at Off all of yours |
| Files it writes | Workspace, temporary folders, Lumen's scratch folders, the shared git directory of a linked worktree | Same | Same. The trial writes outside the workspace | As above |
| Closed in the git directory | `.git` itself, and in it `config`, `config.worktree`, `commondir`, `hooks`, `rebase-merge`, `rebase-apply` and `sequencer`; nested repositories in `modules` and `worktrees` cannot be added, moved or reconfigured | Same names; all of `modules` and `worktrees` is read-only but for the workspace's own entry. `rebase-merge`, `rebase-apply` and `sequencer` only while they exist | Same as Linux. The trial writes one protected folder, not these | Nothing |
| Closed in writable folders | What the git configuration names there: the folder of `core.hooksPath`, included files, programs of filters and helpers. At the top of each folder the entries of `RUN_LATER` (`policy.rs`) | Same | Same; not tried | Nothing |
| The same for a name that is missing | The profile denies the name | An empty stand-in while the command runs | As Linux; not tried | |
| Network at No network | None | None: an empty network namespace | None. The trial connects to this computer and, apart from that, to the router or name server | |
| A host list | Yes, through a loopback port; ports 80 and 443 unless an entry names one | Yes, through a port inside the sandbox; the same ports | No | |
| Unix sockets of other programs | Closed, but for name lookup | Closed: none can be made but connected pairs (`socketpair`, stream and seqpacket) | Not applicable | |
| Processes | Signals only its own. All end with the command, those that left its group and session too, unless it kills the shell Lumen puts around it | Sees only its own, and all end with the command | End with the command; not tried | Windows: a job object ends what it leaves running, and limits nothing else |
| Hidden | Credential folders and files, Lumen's data folder, secret files of other commands, launcher locks | Same | Same, and the Windows places for them. The trial tries one | Nothing |
| Asking for the network | `network: true`, a card only a person answers | Same | Same | |
| Running unasked, asking to leave | Yes, `outside_sandbox: true` | Yes | No | |
| It cannot be set up | The command is refused, and Settings and the card say why | Same | Same | Same |

Plugins that run a program have a [sandbox of their own](../guide/plugins.md#sandbox-for-command-plugins): only granted folders are readable, and there is no network on macOS and on Linux with `bwrap`; with `unshare` only the network is closed; on Windows there is none, and the consent dialog says so.

What was verified: the macOS and Linux columns by tests that run confined commands (`common/src/sandbox/tests.rs`, `lumen-cli/tests/sandbox_hosts.rs`), which fail rather than skip on the Linux runners when there is no sandbox. The Windows column follows Microsoft's documentation and **has not run against the real helper**: no runner has it, and Lumen does not fetch it. Each cell says what Lumen's own trial of an installed helper looks at; what it does not look at is unproven.

### How it is built

- Mechanisms are helper programs, so no `unsafe` code is involved. `bwrap` is taken from system folders only, never `PATH`, and only when this user can change neither the file nor its folder; the same holds for plugins. A level that cannot be enforced refuses the command.
- `sandbox::support` starts a confined command before Lumen says that it can confine one. `Standing` turns that and the setting into the one sentence that Settings and the approval card show.
- The scratch folders (`lumen_common::scratch`) have random names, are made with mode `0700` and never reused when they exist. A command without one does not run. A lock file beside each says that its owner runs; the sweep at the start removes only folders of this user whose lock is free.
- A linked worktree's shared git directory becomes writable only when it links back to the workspace and owns the named `worktrees` entry, so a rewritten `.git` file opens nothing.
- `commondir` in a git directory names another folder that git then takes `config` and `hooks` from, and a `config` can name a program that `git status` starts. It is closed for that reason, and so is moving a prepared folder into `modules` or `worktrees`. `git worktree add` therefore needs to run outside the sandbox.
- Stand-ins (`common/src/sandbox/holds.rs`): bubblewrap and Windows protect files, not names. What is missing is made empty for the time of the command (a folder; for `commondir` a file that says `.`, which to git is the same as none) and removed when the last command that relies on it ends. Git shows none of them. Records lie in `sandbox-holds` of the data folder; after a crash the next command cleans up. A file system that ignores case, and a link in such a place, refuse the command on Linux.
- The system call filter (`seccomp.rs`) is a list of refusals: **a call it does not name is allowed**. It refuses every socket family but internet and netlink, datagram pairs, `io_uring`, key rings, programs for another processor, namespaces of the command's own (`unshare`, `setns`, `clone` with a namespace flag), the mount calls and `chroot`, `bpf`, `perf_event_open`, `userfaultfd`, `open_by_handle_at`, `pidfd_getfd`, and the calls for modules, `kexec`, reboot, swap, accounting, quotas, the kernel log and the clock. `clone3` is answered as unknown, so that programs use `clone`, whose flags a filter can read. `ptrace` and `process_vm_*` stay allowed: they reach only the command's own processes, and debuggers and the leak check of the address sanitizer need them. cargo, npm, go, python, make and git were run under it; what stops working are programs that need a namespace (the sandbox of Chromium, rootless containers) or a Unix socket of their own (Python's `multiprocessing` with its fork server). The filter is a sealed memory file that the system's shell opens for `bwrap --seccomp`.
- The host list (`proxy.rs`, `handoff.rs`) opens one way out of a command without network. On macOS the profile allows one loopback port. On Linux Lumen's verified launcher, the first program inside, opens the port in the sandbox's own network and hands the listening socket to Lumen, so no other program can reach the proxy. The proxy resolves a name only after the list allows it, and follows no listed name to a private or loopback address, nor to any address of this computer, public ones included (403 with the reason; an address that cannot be judged is not followed either). It has no control interface. A host is open on ports 80 and 443, or on the one port its entry names.
- Windows (`windows.rs`): the helper is used only at `C:\Program Files\MXC\wxc-exec.exe`, when a file cannot be made in its folder with this user's rights, when it is signed by Microsoft, held open so that nobody replaces it, and after a trial. The trial runs the same commands twice. Without the helper all of them must work, or the trial would prove nothing. With it a write outside, a write to a protected folder, a hidden file, a connection to this computer and one to the router or name server must fail. One of these going through means no sandbox, and so does a computer that reaches no other one at that moment.
- Variables (`inside.rs`): none that is meant for the command is set on the helper, where `LD_PRELOAD` would run the command's code outside. The helper gets them under names of Lumen's, and the system's shell inside gives them their own back. `Hold::complete` does that for every way a confined command starts. Project variables named `LD_*` or `DYLD_*` are refused altogether, because terminals and agents outside the sandbox get them too.
- Ending a command on macOS (`inside.rs`): Seatbelt lets a process signal only those of its own sandbox, and a copy of the sandbox counts as another one. So the first shell inside stays, and when the command has ended or is cancelled it kills everything it may signal. It first makes sure that Lumen is out of its reach.
- Workspace gate hooks run under the same policy, rooted in the folder they run in, unless their trusted entry says `"sandbox": false`.
- Network access for one command is an explicit approval (`ApprovalContext::network`), and so is running outside the sandbox in the "ask to leave" mode (`ApprovalContext::leaves`). Each has a line of its own on the card, on the phone and for a remote host, whatever other reason there is to ask. That mode marks other commands `ApprovalContext::contained`; only the desktop `ask` and `accept edits` hooks approve them unasked, so `deny` policies and other hosts keep their answer.
- One-click approval (`approval_risk::allows_one_click`) reads a small subset of the shell and refuses the rest. It is a reading aid: a plain command still runs whatever the named program does.

### What Lumen itself starts

What a confined command can write, Lumen does not run outside the sandbox unless the user has seen and trusted exactly that.

- Git (`common/src/proc/git_guard.rs`): every git command of Lumen is made by `git_in`. A nested repository can be written by a command, and git enters one with its settings when it compares files, so filters, hooks and monitors named there would run. Reads (status, diff, log) never enter one and start no program of the repository: no hook, monitor, external diff or text converter, and no filter but those of the user's own configuration outside the repository, such as Git LFS. Actions (commit, stage, switch) run the hooks and filters of the workspace's repository, which a command cannot change; what a nested one names is overruled. The looks before one command run side by side, are remembered while the files of a nested repository stay as they are, and end within 20 seconds together; past that, or with more than 300 nested repositories, the command is refused. Settings that cannot be read, or that are a pipe or a device, refuse the command without being opened, and the message names the file. `gh` and `glab` start git by themselves and get the same through `guard_tool`. A filter that only the repository's own configuration defines does not run for reads, so a file it covers can show as modified until git itself looks at it.
- What a filter hides: a read leaves out the filters that only the repository defines, so the file shows as it lies on the disk, with what the filter would remove. Where there is a sandbox, the filter then runs in it (read-only, no network, 5 seconds), and a file that is not changed after it is not listed. The row and the diff of the others say that the filter was not applied. Staging or discarding a hunk of such a file is refused, because `git apply --cached` runs no filter and would put the removed text into history. Staging and committing whole files run the filter. Git has no copy of what a filter removed, so discarding a section, a folder or a selection, and stashing, leave these files alone.
- An unfinished merge, rebase, cherry-pick, revert or bisect (`lumen-git/src/scm/operation.rs`): git does what the files in the git directory say, which includes `exec` lines and a program `git-merge-<strategy>`. Lumen records what it starts in `git-operations.json` of its data folder (repository, operation, the commit it started from) and drops the record when it is over. Anything else shows as "found, not started here" with what it holds, and nothing happens until the user confirms having started it. Also then every step is refused unless all lists, options and file names in the folders of the operation are on a list of harmless ones. Abort is not refused for `exec` lines, because ending an operation runs none.
- Programs of the project (`trust::pending_tool`): a language server in `node_modules/.bin`, the Python of a `.venv`, a formatter or debug adapter of the repository starts only once the user allowed it, asked with its path. The grant is bound to the path and to the contents of the program and its package, and ends when they change. Packages over 1,000 files or 32 MB are bound by their program and manifest only, and what a package loads from others is not covered. For a virtual environment the grant covers `pyvenv.cfg` and what Python runs at every start (`.pth` files, `sitecustomize`, `usercustomize`), not the packages in it; the question says so, and says whether the program will run in the sandbox or with the user's full access.
- Language servers, formatters and the compiler check (`sandbox::Tools`) run what a project says: build scripts, plugins, configuration that is code. With the sandbox on they run in it, at the same level, and do not start when it cannot be enforced. They live for hours, so nothing that must be kept closed depends on a mount or a stand-in lasting that long: the workspace and all git directories are read-only to them. They write a private temporary folder and the build folders in `sandbox/outputs.rs` that exist; Cargo builds in a private folder when the project has no `target`. A server that is refused another write is noticed by what it reports, and the editor asks about that path once. `.git`, `node_modules`, virtual environments and the entries of `RUN_LATER` are never opened.
- Package caches: a server runs code of the project, and a later build of any project compiles what is unpacked in the cache without checking it again. A `build.rs` written into an unpacked crate of `~/.cargo/registry/src` runs in the next ordinary `cargo build` elsewhere; we tried it. So servers and the compiler check only read the caches, and Lumen downloads as a step of its own (`sandbox/fetch.rs`), confined like a command and with the cache open. That step runs nothing the project names. Cargo starts in the root folder, so it reads no `.cargo/config.toml` and no `rust-toolchain.toml` of the project or above it, gets no `CARGO_*`, `RUSTC*` or `RUSTUP_TOOLCHAIN` variable, and fetches from git with its own library, which runs no hook and refuses a submodule that names a command; the one `git gc --auto` it starts does nothing. Go gets `GOTOOLCHAIN=local`, `GOFLAGS` empty, `GOVCS=*:off`, `GOAUTH=off` and `GOENV=off`, and takes modules from a proxy only. `tests/enforced/fetching.rs` plants each of these. A project that needs one of them is not fetched, and the line above the editor names the command for a terminal.
- `lumen-state/tests/spawn_rules.rs` holds the list `spawn_sites.tsv`: each file with a line that starts a program through one of the known functions, which program where the name is fixed there, and how many. Another one fails the test until somebody has looked at it. Clippy refuses `std::process::Command::new` outside `lumen_common::proc`. The test reads text: it does not see a start behind a new helper function, and it skips files with `test` in their name and what follows the first test module of a file.

### Limits

- Reads outside the credential list are allowed; environment variables given to a command are readable by it. At the Workspace level local TCP services are reachable.
- Running unasked inside the sandbox protects the machine outside the workspace, not the workspace: commands may delete or rewrite project files. Entries that programs run by themselves (`policy.rs` `RUN_LATER`) stay closed at the top of writable folders; build files (`Makefile`, `package.json`, `build.rs`) and settings below the top folder do not. What you start yourself runs them with your full access: a terminal, Run, tests, the debugger, a notebook cell, and a hook of yours that calls a script of the project.
- Open, by name: a nested repository can name a program in its own configuration, which a `git status` outside Lumen's guard starts. That is yours in any terminal, **Lumen's integrated terminal included**, and a shell prompt that shows the state of git runs it without a key pressed, as soon as the prompt appears in the project. Agent CLIs, hooks and other editors run git by themselves too. Lumen's own commands do not start it. Opening such a folder as a project of its own and committing there runs its hooks. An action of Lumen looks at the nested repositories just before it starts; a command that runs at that moment can still change one.
- Open on Linux, by name: `rebase-merge`, `rebase-apply` and `sequencer` of `.git` while they do not exist, because an empty one would make git believe that an operation is unfinished. A command can prepare a rebase there, and `git rebase --continue` in a terminal runs what it holds. Lumen does nothing with one it did not start. A command that runs while Lumen goes on with an operation can still change its files between the check and git's reading them.
- Open on Linux, by name: a build folder (`target` and the like) is checked for links just before `bwrap` mounts it. A command that runs at that moment can put a link in its place, and the server may then write where the link leads. On macOS the real path is checked at each write.
- While Lumen downloads packages, the whole cache of that package manager is writable for that step, not only what is new. Nothing of the project runs in it, but a fault in the package manager itself could change what was there before.
- Open on macOS, by name: a command that kills the shell Lumen puts around it can leave processes running. They stay confined.
- A hard link made before the command is the file itself: if one name lies in the workspace, the command can change it, wherever the other name is. A command cannot make such a link to a file it may not write.
- The host list trusts the host name a client sends (domain fronting and uploads to a listed host are possible), and a listed `localhost` reaches every local TCP service. On macOS any local process may use the port while the command runs.
- Linux: a credential file that another program replaces while a command runs is readable to that command until it ends; credential folders are not affected. Deleting an empty stand-in from outside while a command runs opens its name to that command.
- Linux: two commands at once, one confined to a folder that holds the other's workspace, can race the start of the second by putting a link in place of its workspace.
- A kernel, `sandbox-exec` or MXC flaw is outside this model. Landlock is not used: it can only allow paths, so it cannot hide a credential folder inside a readable tree or close one name in a writable folder, and there is no safe wrapper for it among Lumen's dependencies.

## Documents drawn outside the app

An SVG file or a PDF is untrusted, and a few hundred bytes can make its decoder ask for any amount of memory, recurse until the stack ends or never finish. None of that can be caught inside a process. `lumen_documents` therefore decodes nothing in the app: each decode starts Lumen again as a helper (`lumen_common::isolate`), hands it the bytes over a pipe and takes pixels or an error back.

- One helper does one decode and is ended when it has answered, failed or been given up. Another thread collects it, so one that is stuck in the kernel holds up nothing but its place. Two run at once; others wait for a place, for 15 seconds at most. The app checks every length the helper sends.
- Limits: 1024 MiB on top of the program, 15 seconds, a 64 MiB stack. The viewer names the one that was reached.

| | Memory | Time | Files, network, processes |
| --- | --- | --- | --- |
| Linux | Address space, by the kernel | Processor time by the kernel, wall clock by the app | The helper lowers its limits on open files and processes to 0, so the kernel refuses new ones. `bwrap` with an empty file tree and no network in addition, where it works |
| macOS | Address space, by the kernel, for large allocations. The allocator reserves room for small ones at the start, so the helper watches its resident size for those. That leaves out what the system has compressed: no safe wrapper reads the footprint | As on Linux | As on Linux, with a `deny default` Seatbelt profile |
| Windows | Physical memory by a job object. What it commits is watched by the app, and a helper that cannot be asked counts as over: the safe wrapper (`win32job` 2.1) has no limit for committed memory, nor one for the number of processes. A look comes about every 1.5 ms (measured on hosted Windows), by the high-resolution timer of the standard library's sleep. The worst case: within one such interval, or longer on a machine that is too busy to run the watch, a helper commits all that memory and the page file have left. An allocation elsewhere can then fail, and one in Lumen would end it. The helper is ended at the next look | Wall clock by the app | Not restricted: there is no safe wrapper for a restricted token or an AppContainer |

- The helper asks the app for fonts over the same pipe, by family name. It opens no file.
- It starts from the private copy of Lumen that agents are also launched through, which no confined command can write. Without a copy nothing is decoded.
- What a library prints or panics with can quote the document. The helper prints nothing of it, and the app keeps nothing of its error output, so no crash record is written for it. An abort, which is how a failed allocation and a full stack end, leaves as an ordinary exit on macOS and Linux, so the system writes no crash report. Another fatal signal can still leave one, and so can any crash on Windows. Such a report holds registers and stacks, and on Windows possibly parts of memory, so a piece of the document in it cannot be ruled out. On Linux the helper cannot be dumped. Lumen tells a report about a helper from one about itself by the process id on macOS and Windows.
- While a document is being opened a mark lies in `opening` of the data folder. It goes when a frame with the picture is on the screen; a hidden window paints none, and the mark stays. When it is still there at the next start, the viewer says so and waits for the person.
- What the app itself holds of documents has a limit too: 512 MiB for one process, which is one window. These parts make it up:
  - 160 MiB of decoded pictures: every page, thumbnail and drawing together, counted in bytes. Drawings off screen go first. The view shares the pixels and keeps none of its own.
  - 256 MiB for the file on screen. A PDF is at most that large. An SVG file is at most 64 MiB, and the text of its source view at most 128 MiB as it lies in memory; the footer says when text is left out. Of a PDF the file reader takes only the first KB, never its text.
  - 32 MiB for the text of all other open and recently closed SVG files. Above that the largest is forgotten, and read again when its tab comes back. A second pane that shows such a file is empty until then.
  - 64 MiB for the one answer that is on its way.
- Not in those 512 MiB:
  - Plain text files, and an SVG file while it is edited. They have the limit of the editor: 128 MiB for one file, which takes several times that in memory.
  - Reading a file as text, for a moment: its bytes and its text, at most 64 MiB of bytes for an SVG file.
  - The graphics card, which shares the main memory on many machines. It has a texture of each page, thumbnail and drawing that is visible, and drops it with the first frame that does not show it. While a picture is handed over, the graphics library holds one more copy of it, at most 64 MiB. The app makes none: the helper sends the pixels as the graphics card takes them.
  - Fonts a helper asks for. They go to it from the mapped file and are not copied in the app.
- A request says how many pixels it is for: 200 on the longest side for a thumbnail, the canvas at twice its size for a fitted page, 4096 a side at most. An answer that is larger is refused before its pixels are read.
- No limit is on a PDF as a whole but its file size (256 MB): each page is drawn or fails alone. An SVG is refused beforehand only for what no helper could hold or follow: one picture or pattern tile of more than 268 million pixels, 256 levels of nesting, a chain of 64 references, or 64 MB of text.
- Limits: each window counts its own helpers. Ordinary pictures (PNG, JPEG, GIF, WebP) are still decoded in the app.

## Secrets typed for a command

A value entered for [`request_secret`](../guide/agent-chat.md#secrets-and-steps-by-hand) is not part of the approval decision: the card hands it to the waiting call directly. It is held in memory only, set in the environment of one `run_command` (or a mode 0600 temporary file), masked in that command's output before anything is buffered or saved, masked again in every later tool result of the turn, and overwritten when the turn ends. A command that receives it is always shown for approval. Unattended hooks cannot supply a value, and a phone can send one only over an encrypted or loopback connection, never through the file-based approvals queue. Masking cannot follow a value a command transforms or transmits.

## What an approval shows

Commands, paths, tool arguments, source lines and diffs can carry characters that are not drawn: direction overrides and isolates, zero-width characters, control characters, tag characters. A right-to-left override can make a program whose name ends in `.exe` read as a text file, and other characters can hide part of a command. Lumen draws each one as `‹U+202E›` and the approval card says so. Only the display changes: what runs, opens or is copied by a code block's copy button keeps the original characters.

Ordinary writing is left alone: emoji sequences and flags, Persian and Indic joiners, variation selectors and decomposed Hangul. Sentences on a card in right-to-left scripts keep their direction marks, but not overrides. Chat prose outside code is shown as written.

The same applies to tool rows, file names in the explorer and Source Control, tooltips and code blocks. The editor itself shows the file as written.

## Remote content

Text from a model or a file never fetches anything by being shown:

- Markdown images are not loaded.
- Mermaid diagrams are drawn by `mmdc` in a browser with no network. A diagram that names remote images or styles offers **Load remote content**, which draws that one diagram again with network access.
- The JSON and YAML language servers download no schemas unless **Settings → Editor → Download JSON and YAML schemas** is on. Local `file:` schemas always work.

## What child processes inherit

| Process | Environment |
| --- | --- |
| Terminal panes | Yours, unchanged. Only a status-hook token or SSH prompt channel inherited from an outer Lumen is dropped; each pane gets the ones meant for it |
| Agent CLIs and the commands they start through ACP | Yours, with provider keys, minus `LUMEN_REMOTE_PASSWORD`, `LUMEN_GITEA_TOKEN` and the two inherited values above |
| Built-in agent tool commands, MCP servers | A scrubbed environment |

Keys Lumen reads from its provider config or the credential store are never put into a child's environment. `LUMEN_IPC_TOKEN` stays, because the `lumen` command an agent runs signs in with it. API keys held by the provider layer are wrapped in a type that prints nothing and is overwritten when dropped.

## Path confinement

- File commands (`/newfile`, `/newdir`, `/mv`, `/rm [-r]`, `/undelete`) and `:w <file>` reject paths outside the workspace.
- `/export` defaults to the data directory's `exports/`.
- `.worktreeinclude` accepts relative paths only and ignores `.git`.
- Notes stay inside workspace `.lumen/notes/`.

## Credentials and transport

### URL transport policy

`lumen_common::url_policy::transport_problem` checks base URLs that receive API keys or tokens.

- `https://` allowed.
- `http://` allowed only for loopback (`localhost`, `127.0.0.0/8`, `::1`).
- Non-loopback `http://` requires `LUMEN_ALLOW_INSECURE_HTTP=1` (or `true`/`yes`).
- Other schemes and missing schemes are rejected.

### MCP sign-in

The metadata of an MCP server says where a sign-in leads, so a hostile server chooses those addresses.

- A token goes only to the server it was issued for. Metadata that names another server is refused (RFC 9728 section 3.3).
- Token and registration requests follow no redirect. Every address and every redirect of a metadata document is resolved, checked and connected to as resolved. A server cannot name an address closer to this computer than its own.
- An address of the metadata is refused when its query already holds a parameter of an authorization request (`client_id`, `redirect_uri`, `response_type`, `response_mode`, `scope`, `state`, `resource`, `audience`, `authorization_details`, `claims`, `prompt`, `request`, `request_uri`, `code_challenge*`), when its path has a `..` (also as `..;`) or an escaped `/`, `\` or `%`, or when it is longer than 2,000 characters.
- The authorization server should name itself with `iss` in the redirect (RFC 9207). A wrong `iss` is refused, and so is a missing one that the metadata promised. A redirect that has `iss`, `code`, `state` or `error` twice is refused. One without the right `state` is answered with an error and the sign-in keeps waiting.
- Lumen asks before the browser opens whenever an address of the sign-in (authorization server, sign-in page, token or registration endpoint) is not the server's own. Its own are those on its origin that lie below its path, with the same query if the server has one. Another path or query of a shared host may belong to someone else. Any address on the origin counts when the authorization server stands for the whole host (its identifier has no path) and the host says so itself, in the metadata at its well-known address for exactly this server. A promised `iss` does not matter here: it says who sent the code, not who may have the token.
- The question lists each such address in full with what it is for, and names the server that gets the access token. **Continue** is remembered in `<data dir>/tool-oauth-hosts.json` for that server and exactly those addresses; any change asks again. **Cancel** registers nothing and sends nothing. An agent cannot approve addresses itself: the file is a [protected file](../guide/extensions.md#protected-files).
- A stored sign-in is held to the same rule each time its token is used or refreshed. One that an earlier version made without asking is not used, and Settings → MCP servers says why until you sign in again. Earlier versions did not note who named the authorization server; that is checked at the next refresh.
- Without a person present such a sign-in is refused, with a message that says to approve it in the app.

Remaining risks:

- A hostile server that keeps every address its own is not asked about. Its page can register a client at an honest authorization server and forward the browser there. When the honest server sends no `iss`, Lumen sends the code to the hostile one, which can exchange it. A promise of `iss` in the hostile metadata does not help, because the hostile server can put its own `iss` into the redirect address it registers. Only the honest server can close this, by sending `iss`: the redirect then has two, or the wrong one, and is refused. The MCP specification accepts this risk. What a person can do is read the consent page: it names the service that is about to give access.
- A host whose own metadata names one authorization server for all its tenants vouches for each of them. When that server ignores `resource`, a token for one tenant is good for the others.
- An HTTP, `socks5h` or `socks4a` proxy looks names up itself, so Lumen cannot fix the address it checked, and a name this computer cannot resolve is left to the proxy. For `https` addresses the certificate still has to match the name. A `socks5` or `socks4` proxy is given the checked address.

### Secret files

| File | Protection |
| --- | --- |
| Remote host key, password | 0600, owner-only from temp-file creation. Loading rejects group/other-accessible permissions |
| Remote `authorized_keys` | Written by the user. Loading rejects a file that group or others can write; the server does not start |
| Companion device tokens | Stored as SHA-256 hashes, constant-time compare; a device stored with any other hash pairs again |
| MCP, gateway, remote config | `Debug` output masks secrets |
| Editor temp files | `.lumen-edit-<pid>-<nanos>-<counter>.tmp` then atomic replace |
| Session store, settings, hook trust, plugin state | `write_private`/`write_atomic` |

### Secret scanning

One scanner (`lumen_common::secrets::scan`) serves the git gates, shares and the phone, logs and crash reports, MCP server messages, bot replies and the diff sent for a commit message or pull request draft. Certain shapes (key prefixes, private keys, webhook addresses) stop or are removed; `name = value` guesses only warn. Ordinary tool output is not rewritten, since the agent edits from it. An ACP agent's `fs/read_text_file` of a secret path asks first.

## Companion server (PWA)

Shared HTTP surface of `lumen companion` and `lumen serve`.

| Item | Rule |
| --- | --- |
| Default bind | `127.0.0.1:7341` |
| Non-loopback bind | Built-in HTTPS with a local CA (`<data dir>/companion-tls/`, files `0600`); `--insecure-http` forces plain HTTP with a warning |
| Pairing | One-time six-digit code printed at startup. Exchanged via `POST /api/pair` JSON body; never in a URL query |
| Pairing code lifetime | Short TTL from startup (minutes constant); burned on success |
| Brute-force guard | Every wrong guess counts, against every live code (start-up code, `lumen pair new` code, QR secret), compared in constant time. After 10 failures in 60 s, all pairing requests get 429 until the window ends. A code that has had 30 wrong guesses is burned and then answers 403 |
| What the phone can read | Diffs and tool output are redacted: credential-shaped values are masked, and a credential file (`.env`, keys, `.ssh/`, the same list the viewer blocks) shows no content. This limits screenshots and shoulder-surfing only: a paired phone can type into a shell |
| Device token | At most 256 bytes; cookie `lumen_device`, `HttpOnly; SameSite=Strict; Path=/`, `Max-Age=30 days`, no `Domain` |
| TLS | Cookie gains `Secure` in built-in HTTPS mode, with `--tls-proxy` or with `X-Forwarded-Proto: https`; leaf fingerprint is served by `/api/tls` and encoded in the pairing QR |
| CSRF | A state-changing request with `Origin` must match `Host`; otherwise 403 |
| Basic auth | Only on loopback or with `--insecure-http` |
| Security headers | `nosniff`, CSP, frame denial |
| Error responses | 500 body leaks no paths or internals; oversized headers close with 431 |

- `/pair` serves the page without any code in the URL. Device list and revoke APIs never expose `token_hash`.
- The event stream re-requests every 2 s with `Last-Event-ID` for partial resume.
- TLS is built in for network binds (local CA + leaf, fingerprint verification on the pair page); a reverse proxy or `tailscale serve` still works with `--tls-proxy`. See [companion-tls.md](companion-tls.md).
- `lumen serve` holds `serve.lock` (one per data directory) and defaults approval to `ask`. Run it instead of the desktop app on the same data directory.

## Remote SSH clients and discovery

- Remote workspaces spawn the system `ssh` with the user's configuration; Lumen passes `ControlMaster=auto`, `ControlPath=<data dir>/ssh/cm-%C.sock` and `ControlPersist=600` and never sets `StrictHostKeyChecking=no` or replaces `UserKnownHostsFile`. Host key failures and changed keys stop the connection with an actionable message.
- `lumen remote --stdio` paths are canonicalized and must stay inside the active workspace (`..` and escaping symlinks refused); file reads are capped at 256 KiB; prompts reuse the REPL command allow-list and run with approvals denied.
- mDNS advertisement is a child process (`dns-sd` or `avahi-publish-service`) ended with the companion; TXT records carry only `path`, `proto` and an optional hex leaf fingerprint.
- A `tailscale cert` pair lives under `<data dir>/companion-tailscale/` in a `0700` directory and is only served on a non-loopback bind without `--insecure-http`/`--tls-proxy`.

## Remote SSH server

`lumen remote` (`lumen-remote`).

- Default bind `127.0.0.1:2222`; network exposure requires an explicit `--bind`.
- Creates and keeps an Ed25519 host key in the data directory. Existing keys must be 0600.
- Auth: public keys from `authorized_keys` or a generated data-directory password (fixed by `LUMEN_REMOTE_PASSWORD`). An empty password means no password and never allows a blank login.
- An `authorized_keys` line with options the server cannot enforce (`from=`, `command=`, ...) is ignored, so that key cannot log in. `restrict` and the `no-*` options are accepted.
- One connection may hold at most 4 channels.
- The REPL handles an allowlist only. `!cmd` lines and unlisted slash commands are refused, never forwarded to the model or a shell.
- Channel queues are bounded (output 256 chunks, input 1024).
- A connection that does not authenticate within 30 s is dropped; idle connections close after 24 h.

## Local data and contention

- Telemetry and crash reporting are local-first and opt-in. Events stay under `telemetry/` and redacted crash reports under `crashes/`; an optional upload endpoint is used only after opt-in, while `crash.json` remains the local panic record.
- `sessions.lock`, `workspace-trust.json`, and `plugin-state.lock` coordinate concurrent writers.
- Corrupt files leave a `.corrupt` copy before overwrite.

## Outgoing HTTPS

Every HTTPS and `wss://` connection Lumen opens uses rustls with the aws-lc-rs provider (`lumen_common::net_tls`): TLS 1.3, TLS 1.2 still allowed, X25519MLKEM768 key exchange offered first. The trust settings of the system decide which certificates are accepted, so a company proxy or an internal model server works once the computer trusts its authority. Nothing accepts an invalid certificate, and a refusal names the server.

**This is a change.** Earlier builds judged HTTPS with a Mozilla list of authorities shipped inside Lumen. Now the list is the computer's, as for browsers, curl and git. Any authority installed there (by an administrator, antivirus software or a debugging proxy) can read what Lumen sends over HTTPS, provider keys and bot tokens included. The updater still requires a signed release, whatever the certificates say.

On Linux and BSD, `SSL_CERT_FILE` or `SSL_CERT_DIR`, when set, **replaces** the system's certificate store rather than adding to it, and `openssl.cnf` is not read. Whoever sets the variable (a shell profile, a project script) decides whom Lumen trusts, so it is never silent: Settings → Advanced → Network, `lumen doctor` and the start-up log name the variable and the path. macOS and Windows ignore both. A desktop start imports them, and the proxy variables, from the login shell, as a terminal start has them.

HTTPS requests and websockets (browser control and the chat connectors) use the proxy in force; loopback never does. A proxy URL that cannot be used refuses requests instead of sending them directly.

## Open risks and unverified areas

- Some `lumen-state` APIs still return `Result<_, String>`.
- Companion built-in HTTPS is tested with a rustls client and an opt-in headless Chrome run; a physical phone and an external TLS reverse proxy are still unverified.
- Windows and Linux permission, sandbox and terminal-daemon paths are not verified at runtime outside CI. The Windows command sandbox has not run with Microsoft's helper at all.

### Outbound fetch DNS pinning

`web_fetch` and the integrations readable-fetch helper validate a URL by resolving its host once, checking every resolved address against the blocked ranges in `lumen_common::web_policy`, and then connecting only to those validated socket addresses through a pinned ureq resolver. The original host name is still sent as `Host` and used for TLS SNI, so a DNS answer that changes between validation and connect cannot reach another address. Redirects repeat the resolve-validate-pin step per hop. `run_command` snapshots workspace file hashes and bounded contents before and after the command for checkpoints; `.git`, `.lumen`, dependency and build folders are excluded.


## Platform services

The control endpoint is a private Unix socket (or loopback TCP) guarded by capability tokens, the MCP server is read-only unless the operator grants more, updates are verified (Ed25519/minisign signature or checksum) and installed only on a click, telemetry and crash upload are opt-in and need a user-configured https endpoint. See [MCP server](../guide/mcp-server.md).
