section: Added

- An optional command sandbox (**Settings → Agents → Command sandbox**) confines the shell commands agents run: writes only to the workspace and temporary folders, credential folders hidden, and at **No network** no network unless you allow one command. It uses macOS Seatbelt or Linux bubblewrap, is off by default, and refuses commands it cannot confine. Windows has no sandbox; agent commands there run in a Job Object, so what they leave running ends with them.
- On Windows, shells and agent CLIs now survive the app quitting, held by the terminal daemon over a named pipe.
