section: Changed
- One permission control shows the mode and the approval policy together: Plan only, Ask first, Edit freely, Run without asking and Full access. It sits beside the message box and in Settings > Agents, with the command sandbox and the terminal agents next to it. The stored settings are the same two as before; a pair without a name is shown as Custom and stays until you choose another value.
- `/permission` sets both by name. `/mode`, `/approvals`, `/plan` and `--approvals` work as before.
- On macOS, and on Linux where `bwrap` works, a new installation runs agent commands inside the command sandbox. An existing installation keeps its choice.
- `lumen ask`, and a remote turn whose client shows no cards, refuse a question at once instead of after minutes.
