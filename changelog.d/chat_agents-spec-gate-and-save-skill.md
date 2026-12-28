section: Added

- A task of an orchestration run can carry a goal, non-goals and numbered acceptance criteria, each optionally bound to a check command. It passes only when every check passes and the other criteria are approved by you or by a freshly started verification session. Plan files take a `spec`, `add-task` takes `--acceptance`, and each judgement is recorded in the run's evidence ledger.
- Save as skill: `/save-skill`, or the button on a chat's Evidence page, drafts a `SKILL.md` from a finished chat with secrets and home paths removed, and opens it unsaved for you to edit.

section: Changed

- Check commands of orchestration gates now obey the administrator policy, the repository's trusted hook gates and the command sandbox.
- A worker or reviewer of an orchestration run can no longer approve a gate with `lumen orchestrate gate`.
