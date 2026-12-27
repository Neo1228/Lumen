section: Security
- Approval cards (on the phone too), commands, paths, tool arguments, diffs and code blocks show invisible and direction-changing characters as `‹U+…›`, so text cannot read as something other than what runs. Emoji and right-to-left writing are unaffected.
- Mermaid diagrams are drawn without network access; a diagram that names remote content offers to load it.
- The JSON and YAML language servers no longer download schemas unless the new editor setting allows it.
- Agent CLIs no longer receive Lumen's own remote password, forge token or an outer Lumen's hook token. Your environment and provider keys are passed on as before.
- API keys held by the provider layer never print and are overwritten when dropped.
