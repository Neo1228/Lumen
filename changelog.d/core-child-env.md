section: Fixed

- A terminal kept by the terminal daemon no longer receives the status-hook token or password-prompt channel of an outer Lumen, and the daemon's process now gets only the variables it needs.
- The terminal daemon checks its token in constant time.
