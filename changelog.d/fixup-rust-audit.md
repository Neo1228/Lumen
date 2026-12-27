section: Fixed

- Restoring files no longer deletes or misreports files a command changed but Lumen never captured
  (over 2 MiB or past the snapshot limits). They are listed and left as they are.
- Stop keeps the file changes and token usage the turn still reports, and the folder stays claimed
  until the provider has exited. Cancelled and failed turns record their token usage.
- Test gates reported over `lumen orchestrate done`, `gate` and `tick` run in the background instead
  of freezing the window. A locked store or full disk no longer loses a finished agent's result,
  large run logs are compacted, and cancel works even when a log cannot be written.
- Plan mode and approvals cover opening, closing and switching browser tabs.
- Only a real rate or usage limit switches accounts or schedules "continue"; a request id or crash
  report that mentions 429 does not.
- A background command past the limit of 16 now waits its turn instead of being dropped, so panels
  no longer stay loading.
- Approval cards close when the agent withdraws the request, an oversized agent message fails the
  turn with an error, and damaged device, browser allow-list, approval-rule and orchestration
  settings files are kept aside before being replaced.
- Lock files are now operating-system locks, so two Lumen processes can no longer both hold one.
- A command that timed out, was cancelled or was killed says which, and keeps the output it printed.
- A bot run that crashes no longer leaves its conversation busy, and a slow connector no longer
  delays `/stop` or approval answers elsewhere.
- Automatic diagnostics also run after edits by Claude Code and Codex.
