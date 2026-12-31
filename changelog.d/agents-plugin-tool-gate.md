section: Added

- A plugin can stop tool calls: a format-2 plugin that declares the hook `on_pre_tool_use` is asked before each call of an agent and answers `refuse`, with a reason, or `pass`. It comes after your own gate hooks and the administrator policy and can only make them stricter. The consent dialog names the ability, and a plugin you allowed earlier asks again.
- `"onError": "deny"` on that hook refuses the call when the plugin gives no usable answer (it cannot start, crashes, takes too long or answers something else). `"pass"`, the default, lets the call go on and says so in the status line. The value was accepted and ignored before; on hooks that only announce something, `"deny"` is now refused when the manifest is read.
- Such a plugin keeps its say: it runs from a private copy of the files you allowed, checked before every start; agents cannot change its files or its consent, nor turn it off with `lumen plugin`; and its 30 seconds count once per call. When it is passed over, the inbox names it and the reason.
- Orchestration check commands are judged by plugins and by every rule that judges an agent's call.

section: Fixed

- `/plugins untrust` withdraws the consent of a format-2 plugin. It said so and left the plugin active.
- Consent and the on and off of a plugin are kept by where it comes from. A repository's plugin no longer shares them with a plugin of yours that has the same id.
- A damaged record of plugin consent refuses tool calls instead of forgetting which plugins judge them. It has a second copy, and `/plugins untrust all` clears it.
- The refusal after a removed hook file names the folder and the command that ends it.
