section: Added

- A plugin can stop tool calls: a format-2 plugin that declares the hook `on_pre_tool_use` is asked before each call of an agent and answers `refuse`, with a reason, or `pass`. It comes after your own gate hooks and the administrator policy and can only make them stricter. The consent dialog names the ability, and a plugin you allowed earlier asks again.
- A plugin that is not there to answer refuses the call: it was changed, removed or made unreadable, its program is missing, its process ended, or it takes more than 30 seconds. The refusal names both ways to take its say away. Agents cannot change its files or its consent, nor turn it off with `lumen plugin`, and it runs from a checked copy that the command sandbox closes to them.
- `"onError"` on that hook decides when the plugin answers something else: `"deny"` refuses the call, `"pass"`, the default, lets it go on and says so in the status line and the inbox. The value was accepted and ignored before; on hooks that only announce something, `"deny"` is now refused when the manifest is read.
- Orchestration check commands are judged by plugins and by every rule that judges an agent's call.

section: Fixed

- `/plugins untrust` withdraws the consent of a format-2 plugin. It said so and left the plugin active.
- Consent and the on and off of a plugin are kept by where it comes from. A repository's plugin no longer shares them with a plugin of yours that has the same id.
- A damaged record of plugin consent refuses tool calls instead of forgetting which plugins judge them. It has a second copy, and `/plugins untrust all` clears it.
- The refusal after a removed hook file names the folder and the command that ends it.
- Undoing a refused change to a protected file no longer follows a link that a command put in the place of a folder above it, and says how many of the files it took away it could not keep.
- On Linux with bubblewrap a plugin that had stored nothing yet could not start, nor one whose `main.program` is a name such as `python3`, and a plugin could end with the task that started it.
- A plugin that logs more than 8 MiB, or sends one message larger than 1 MiB, goes on running.
