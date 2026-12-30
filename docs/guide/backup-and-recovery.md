# Backup, recovery and removal

## Safe mode

If Lumen dies three times in a row before it has been up for 30 seconds, the next start is a safe one: plugins, MCP servers, workspace event hooks, automations and bot connectors are off. Gate hooks stay on, because they only restrict what an agent may do. A banner offers **Restart normally**. Start it yourself with `lumen --safe-mode`.

## Export and import settings

**Settings > General > Settings file** writes `lumen-settings.json` to Downloads: settings, shortcuts, themes, approval rules, provider, agent and MCP configuration, and the list of installed plugins. Secret values are left out; `secret:` and `${VAR}` references stay.

Import shows every change first. It merges: what only this computer has stays, replaced files are copied to `profile-before-import` in the data folder, and an entry that points to a new URL or command does not inherit the old entry's credentials. Plugins are listed, never installed. Read the preview of a file you did not make: rules and MCP servers allow programs to run.

## Import from VS Code or Cursor

**Settings > Editor** offers the import when it finds user settings of VS Code, Cursor, VS Code Insiders or VSCodium (default profile). It maps fonts, indentation, word wrap, theme (light or dark), saving options, Vim mode and single-stroke shortcuts of common commands. Everything else is listed as not imported.

## Uninstall

`lumen uninstall` lists what Lumen created: agent status hooks, stored secrets, the Windows link handler and the data folder. Nothing is removed without `--yes`, and Lumen must be closed. **Settings > Privacy > Remove Lumen data** shows the same list.

Kept on purpose: your projects (including their `.lumen` folders), worktrees (they can hold uncommitted work), and folder-trust entries that agent CLIs keep in their own settings. Remove the application itself the way you installed it.
