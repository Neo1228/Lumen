section: Fixed
- Editing an automation no longer rewrites a custom cron schedule. Hourly edits the minute, a bad time is reported, new schedules use the local time zone and a saved but disabled automation says it is off.
- Removing an automation honours the confirmation setting and removes its run history.
- `lumen orchestrate start` and `run` work on the shell's folder when the app is open. The Orchestration page copies a command for the open project, steps through stored runs, cancels a run, approves or rejects a review and shows readable times.
- The New workspace dialog shows an editable branch and follows the Git branch settings and the General workspace folder, as `/worktree new` does. The second worktree location setting is merged into the first.
- A mistyped slash command keeps your text. `/undo` is now `/rewind 1`, and `/rewind restore` also brings back a cleared transcript.
- The note command is `/status-note`; `/checkpoint` still works and says that no files were saved.
- Turn complete, error and background job notifications have switches, notification sounds can be turned off and agent tasks have their own sound.
- Notes can be renamed and moved to the Trash, skills can be removed, and finished browser downloads can be shown in their folder.
- Settings an administrator manages look locked.

section: Changed
- App rail, Inbox button and Multiple windows moved from Experimental to Appearance. The duplicate idle-agent switch and the "Where models run" voice control are gone.
- Names are consistent: New session, Open for artifacts, Workspaces for the settings pane, and in Korean 패널 for a pane and 창 for a window.
