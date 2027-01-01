section: Changed
- One permission setting replaces the mode and the approval policy: Plan only, Ask first, Edit freely, Run without asking and Full access. It sits beside the message box and in Settings > Agents, with the command sandbox and the terminal agents next to it. Stored settings become the value that allows no more than the two did together.
- `/permission` and `--permission` of `lumen ask` and `lumen serve` choose it. `/mode` and `/approvals` still work, and `--approvals` works for one more release.
- On macOS a new installation runs agent commands inside the command sandbox. An existing installation keeps its choice.
- A remote session can only make the permission stricter than the one stored on the machine, and `lumen ask` and `lumen serve` store only a permission you name for `lumen serve`.
- Plan only says what it cannot hold: an ACP agent without a plan mode runs what it does not ask about.
