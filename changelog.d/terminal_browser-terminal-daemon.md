section: Added
- **Terminals survive quit** — on macOS and Linux the first terminal of each pane, with its shell or agent CLI, runs in a background terminal daemon; after a quit or crash the next run joins it again with screen and scrollback. `lumen terminal-daemon status|restart|run` manages it. Closing a terminal tab still ends its shell.
