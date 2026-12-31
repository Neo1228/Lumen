section: Added

- A plugin can stop tool calls: a format-2 plugin that declares the hook `on_pre_tool_use` is asked before each call of an agent and answers `refuse`, with a reason, or `pass`. It comes after your own gate hooks and the administrator policy and can only make them stricter. The consent dialog names the ability, and a plugin you allowed earlier asks again.
- `"onError": "deny"` on that hook refuses the call when the plugin gives no usable answer (it cannot start, crashes, takes too long or answers something else). `"pass"`, the default, lets the call go on and says so in the status line. The value was accepted and ignored before; on hooks that only announce something, `"deny"` is now refused when the manifest is read.

section: Fixed

- `/plugins untrust` withdraws the consent of a format-2 plugin. It said so and left the plugin active.
