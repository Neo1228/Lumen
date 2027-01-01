section: Changed
- One permission setting replaces the mode and the approval policy: Plan only, Ask first, Edit freely, Run without asking and Full access. It sits beside the message box and in Settings > Agents, with the command sandbox and the terminal agents next to it. Stored settings become the value that allows no more than the two did together.
- `/permission` and `--permission` of `lumen ask` and `lumen serve` choose it. `/mode` and `/approvals` still work, and `--approvals` works for one more release.
- On macOS a new installation runs agent commands inside the command sandbox. An existing installation keeps its choice.
- A remote session can only make the permission stricter than the one stored on the machine, and a run of the command line stores none of its own.
- An ACP agent without a plan mode does not start under Plan only; the message says why and what to choose.
