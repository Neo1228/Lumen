# TerminalBrowser: markdown tab shortcut defaults

File: `crates/lumen-state/src/keymap/table.rs` (SidebarHome owns this file), lines ~903-904.

Change:

```
bindable("tab.newMarkdown", "New markdown tab", Tabs, &[], &[]),
bindable("tab.openMarkdown", "Open markdown tab", Tabs, &[], &[]),
```

to:

```
bindable("tab.newMarkdown", "New markdown tab", Tabs, &["Mod+Shift+M"], &["Mod+Shift+M"]),
bindable("tab.openMarkdown", "Open markdown tab", Tabs, &["Mod+Shift+O"], &["Mod+Shift+O"]),
```

Reason: the reference (`definitions-core-2.ts:133-145`) binds these on every platform to
Mod+Shift+M / Mod+Shift+O. The floating workspace empty state (`floating_terminal.rs`) shows each
row's shortcut from `State::shortcut_label`, so these two rows currently render without keycaps
while the reference fixture `zz-full/FloatingFixture:open` shows ⌘⇧M / ⌘⇧O.
