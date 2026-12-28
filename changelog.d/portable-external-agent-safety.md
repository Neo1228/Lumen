section: Security

- Claude Code chats now record the files they change, including what shell commands write, so they appear in the changed-files list and can be undone.
- Gate hooks now get the real paths and command of Codex and ACP tool calls, so a rule on a path applies to them.
- While a workspace has pre-tool gates, Codex and ACP agents are kept asking even in full access, and their turns are held to the post-tool and stop checks. Codex then runs with the `untrusted` approval policy, so Build mode shows a card for each command and patch.
- Claude Code, Gemini CLI, Droid, Qwen Code, Kimi and Copilot CLI running in Lumen's terminals are held to the pre-tool gates through `lumen hook gate`, installed with the agent status hooks.
- Every agent's tool calls now pass one admission path. A path rule judges a file the same way whoever writes it: symlinks, `..` and letter case are resolved, and a patch is judged file by file.
- A call is not started once you stopped the turn.
- The agent status hook server no longer wakes about a hundred times a second while idle.
