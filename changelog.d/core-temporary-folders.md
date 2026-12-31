section: Fixed

- Lumen no longer leaves its temporary folders for command output, confined commands and secret files behind. They are removed when the app or a `lumen` command ends. Those left by a crash or a kill are removed the next time the app, `lumen ask` or a command that keeps running (`serve`, `companion`, `remote`, `orchestrate run`, `mcp tools`) starts. Folders left by earlier versions stay until the system clears its temporary folder.
- Another user of the same computer can no longer prepare these folders in advance on Linux: their names are random, only you can enter them, and Lumen refuses one that already exists. A command does not run when no private folder can be made.
- Starting Lumen no longer removes the temporary folders of another Lumen that still runs in a container with the same temporary folder.
