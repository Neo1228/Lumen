section: Changed

- A plugin that does not start says why: the refusal names the program, the last line of its error output and its log, and for a program name the sandbox could not run, which file on `PATH` that was.
- A plugin that sends a message that is not valid JSON ends its question at once instead of after 30 seconds, and is asked again for the next call.
- Lumen tells you when a plugin runs with a weaker sandbox than when you allowed it. On Linux it uses `bwrap` only from `/usr/bin`, `/bin`, `/usr/local/bin` and the NixOS system profile.
- A format-1 plugin that names the hook `on_pre_tool_use` is refused with a note that format 2 is needed. It was accepted and never asked.

section: Fixed

- With `"onError": "pass"`, a plugin whose host call failed, for a limit an agent can use up, no longer lets the call go on with a bad answer.
- A plugin start that the system does not finish ends with a message instead of holding up the call, and one that failed for want of a thread is tried again.
- On NixOS, plugins run in `bwrap`.
