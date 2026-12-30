section: Changed

- Terminal, chat, language server, debug adapter, CLI and agent hook output now wakes the window at once instead of waiting for the next poll.
- An idle window with a language server open, and a silent running turn, wake the processor far less often.
