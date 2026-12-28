section: Security

- Installing agent hooks again no longer replaces your agent configuration: it merges into the file as it is, refuses files it cannot read, and follows the agents' config folder variables.
- Gate hooks now cover every task folder a call touches, nested repositories in terminals, Claude Code's PowerShell and Monitor tools, patches of any size, broken symlinks and relative worktree links.
- Gates refuse instead of allowing when a decision follows other output, a gate script changes during a turn, a hook payload is unknown, a hook is late, or the gate memory is damaged.
- ACP and Codex: calls made without asking are reported, older Codex versions are named, and writes replace files atomically.
- A long stored line can be read back in full with `read_file`.
