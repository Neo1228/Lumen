section: Added

- An ACP agent's turn goes on while Lumen is closed (macOS and Linux; Windows with the terminal
  daemon opt-in). The next launch rebuilds the reply and brings back the permission and question
  cards the agent is waiting on; nothing answers for you meanwhile. Stop still ends the agent.

section: Changed

- The terminal daemon speaks a second protocol version. A daemon started before the update keeps
  serving its shells; ACP turns run inside the app until that daemon has ended.
