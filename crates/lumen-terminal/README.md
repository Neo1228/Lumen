# lumen-terminal

Terminal pane backend: PTY session over `portable-pty`, an `alacritty_terminal` screen model, xterm key/paste/mouse encoders and an on-disk snapshot store for restart restore.

## Public surface

- `terminal`: session lifecycle, resize, keys, paste, mouse, find and search, cwd and shell integration
- `terminal_store`: snapshot persistence for restoring terminals across restarts
- Screen is parsed on the PTY reader thread under a fair lock; unchanged rows are shared, not copied

## Dependencies

`lumen-common`, `lumen-i18n`, `lumen-core`, `portable-pty`, `alacritty_terminal`, `serde`, `serde_json`, `unicode-width`, `anyhow`.

## Test

```sh
cargo test -p lumen-terminal
```

## Status

Stable; scrollback is capped by bytes and closing a tab stops its shell tree.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
