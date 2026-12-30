//! Terminal pane rows.

use super::Category::Terminal;
use super::{ActionDef, bindable};

pub(super) static SPLITS: &[ActionDef] = &[
    // Terminal panes
    bindable(
        "terminal.splitRight",
        "Split terminal right",
        Terminal,
        &["Mod+D"],
        &["Mod+Shift+D"],
    )
    // Vim normal mode owns Cmd+D (scroll), so the editor reads it first.
    .after_target()
    .palette("split_terminal"),
    bindable(
        "terminal.splitDown",
        "Split terminal down",
        Terminal,
        &["Mod+Shift+D"],
        &["Mod+Shift+\\"],
    )
    .palette("split_vertical"),
];

pub(super) static PANES: &[ActionDef] = &[
    // Terminal pane additions (SetPanesC43)
    bindable("terminal.clear", "Clear active pane", Terminal, &[], &[]),
    bindable(
        "terminal.equalizePaneSizes",
        "Equalize pane sizes",
        Terminal,
        &[],
        &[],
    ),
    bindable(
        "terminal.expandPane",
        "Expand or collapse pane",
        Terminal,
        &["Mod+Shift+Enter"],
        &["Mod+Shift+Enter"],
    ),
    bindable(
        "terminal.copySessionId",
        "Copy Session ID",
        Terminal,
        &[],
        &[],
    ),
    bindable(
        "terminal.clearPaneTitle",
        "Clear Pane Title",
        Terminal,
        &[],
        &[],
    ),
];

pub(super) static KEYS: &[ActionDef] = &[
    bindable(
        "terminal.closePane",
        "Close active pane",
        Terminal,
        &[],
        &[],
    ),
    bindable(
        "terminal.focusNextPane",
        "Focus next pane",
        Terminal,
        &[],
        &[],
    ),
    bindable(
        "terminal.focusPreviousPane",
        "Focus previous pane",
        Terminal,
        &[],
        &[],
    ),
    bindable("terminal.search", "Search active pane", Terminal, &[], &[]),
    bindable("terminal.setTitle", "Set pane title", Terminal, &[], &[]),
    bindable(
        "terminal.copySelection",
        "Copy terminal selection",
        Terminal,
        &[],
        &["Mod+Shift+C"],
    ),
    bindable("terminal.paste", "Paste into terminal", Terminal, &[], &[]),
    bindable(
        "terminal.selectAll",
        "Select all terminal text",
        Terminal,
        &[],
        &[],
    ),
];
