section: Fixed

- Restarting a remote terminal tab, also after an app restart, reconnects to its host instead of starting a local shell.
- Saved commands, debugger launches, plugin text and "Open in terminal" no longer type into a remote tab.
- File links and relative paths printed in a remote tab no longer open local files with the same name.
- With several hosts connected, a remote prompt is sent only to the host you choose.
- Removing a saved host no longer leaves another host stuck at "Connecting".
- A dropped SSH session or port forward no longer keeps showing as connected.
- A changed SSH host key is reported as changed.
- SSH connections work on Windows and with long data directory paths, where connection sharing is not available.
- `lumen host list` lists saved hosts and `lumen host rm` removes them.
