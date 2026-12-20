# TerminalBrowser: terminal context menu row order and labels

File: `crates/lumen-state/src/tests/menu_keys.rs` (SidebarHome), both `terminal.body` and
`dock.3.terminal.copy` expectations.

The terminal context menu now follows the reference grouping with Title Case labels. Replace the
two expected lists (no link, single pane, no broadcast, floating terminal closed) with:

```
"Copy", "Select All", "Paste", "Quick Commands…", "Find…", "Command History…",
"Split Terminal Right", "Split Terminal Down", "Open Floating Terminal", "Set Title…",
"Copy Terminal Output", "Copy Last Command Output", "Restart Terminal", "Clear Screen",
"Reset Terminal",
```

Reason: M01, M02, M04, M11 of the terminal audit; the labels are catalog source strings with new ids
`terminal_browser.menu.*`.
