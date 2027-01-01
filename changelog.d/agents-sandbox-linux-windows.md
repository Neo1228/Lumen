section: Changed
- The command sandbox on Linux now does what it does on macOS: "Ask to leave", the list of allowed hosts, and files that do not exist yet stay protected. Programs in it can no longer make Unix sockets, which led to container daemons and agents outside.
- On Windows the command sandbox works through Microsoft's `wxc-exec.exe` when you install it. Without it, Settings says what is missing and commands are still refused at a chosen level.
- Settings and the approval card say in one sentence how far a command is really confined on this computer.
