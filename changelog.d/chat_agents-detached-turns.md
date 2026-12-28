section: Added

- An ACP agent's turn goes on while Lumen is closed (macOS and Linux; Windows with the terminal
  daemon opt-in). The next launch rebuilds the reply and brings back the permission and question
  cards the agent is waiting on; nothing answers for you meanwhile. Stop still ends the agent.

section: Changed

- The terminal daemon speaks a new protocol version. Shells held by a daemon of an earlier
  version are not joined by this one; that daemon ends them on its own after a day.
