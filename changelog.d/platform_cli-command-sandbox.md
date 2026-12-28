section: Added

- An optional command sandbox (**Settings → Agents → Command sandbox**) confines the shell commands agents run: writes only to the workspace and temporary folders, credential folders hidden, and at **No network** no network unless you allow one command. It uses macOS Seatbelt or Linux bubblewrap, is off by default, and refuses commands it cannot confine. Windows has no sandbox; agent commands there run in a Job Object, so what they leave running ends with them.
- On Windows, the terminal daemon can keep shells and agent CLIs running after the app quits, over a named pipe. It is off unless `LUMEN_WINDOWS_TERMINAL_DAEMON=1` is set.
