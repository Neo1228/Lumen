//! Hover tooltips: the label for a control key and the overlay that shows it.

use crate::state::CenterTab;
use crate::view::prelude::*;
use crate::view::text::text_width;
use crate::view::theme::{FS_SMALL, RADIUS_MD};
use crate::view::widgets::fixed_label;

pub(super) fn shortcut(letter: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{letter}")
    } else {
        format!("Ctrl+{letter}")
    }
}

pub(super) fn tooltip_label(state: &State, key: &str) -> Option<String> {
    match key {
        key if key.starts_with("scm.") || key.starts_with("inspector.tab.") => {
            crate::view::inspector::source_control::tooltip(state, key)
        }
        "rail.workspaces" => Some("Sessions".to_owned()),
        "rail.inbox" => Some("Inbox".to_owned()),
        "rail.terminal" => Some("Terminal".to_owned()),
        "rail.agents" => Some("Launch agent".to_owned()),
        "rail.split" => Some("Split with terminal".to_owned()),
        "rail.settings" => Some("Settings".to_owned()),
        "nav.sidebar_toggle" | "sidebar.toggle" => {
            Some(format!("Toggle sidebar ({})", shortcut("B")))
        }
        "nav.new" | "tab.new" => Some(format!("New session ({})", shortcut("N"))),
        "nav.settings" => Some("Settings".to_owned()),
        "nav.search" => Some("Search sessions".to_owned()),
        "inbox.toggle" => Some("Inbox".to_owned()),
        "inspector.toggle" | "inspector.header.toggle" => {
            Some(format!("Toggle inspector ({})", shortcut("I")))
        }
        "inspector.close" => Some("Close inspector".to_owned()),
        "files.refresh" => Some("Refresh Explorer".to_owned()),
        "status.files" => Some("Show workspace files".to_owned()),
        "status.ports" => Some("Listening ports in your workspaces".to_owned()),
        "status.blame" => state.blame_chip(),
        "status.pet" => Some("Show or hide the pet".to_owned()),
        "status.usage" => Some("Tokens and spend in this app so far".to_owned()),
        "workspaces.new" => Some("New workspace".to_owned()),
        "workspaces.cleanup" => Some("Clean up workspaces".to_owned()),
        "workspaces.sort" => Some(state.workspace_list_view().sort.label().to_owned()),
        "workspaces.group" => Some(state.workspace_list_view().group_by.label().to_owned()),
        key if key.ends_with("terminal.quick") => Some("Quick commands".to_owned()),
        "viewer.back" => Some("Back to files".to_owned()),
        "viewer.reload" => Some("Reload file".to_owned()),
        "viewer.find" => Some(format!("Find in file ({})", shortcut("F"))),
        "viewer.copy" => Some("Copy file".to_owned()),
        "viewer.edit" => Some("Edit file".to_owned()),
        "viewer.save" => Some(
            if state.inspector().editor.is_some_and(|editor| editor.dirty) {
                "Save file".to_owned()
            } else {
                "File saved".to_owned()
            },
        ),
        "viewer.preview" => Some(if state.inspector().viewer_preview {
            "Show source".to_owned()
        } else {
            "Preview Markdown".to_owned()
        }),
        "inspector.wide" => Some("Toggle inspector width".to_owned()),
        "tab.overflow" => Some("More tabs".to_owned()),
        "terminal.copy" => Some("Copy terminal output".to_owned()),
        "terminal.restart" => Some("Restart terminal".to_owned()),
        "terminal.chat" => {
            let split_mode = state.terminal_split_active()
                || (state.panels().split_terminal && state.panels().center_tab == CenterTab::Chat);
            Some(if split_mode {
                "Close split".to_owned()
            } else {
                "Back to chat".to_owned()
            })
        }
        "resize.left" | "resize.right" => Some("Drag to resize".to_owned()),
        "chat.find.close" => Some("Close find".to_owned()),
        "chat.find.next" => Some("Next match".to_owned()),
        "chat.find.prev" => Some("Previous match".to_owned()),
        "chat.find.field" => Some("Find in chat".to_owned()),
        "chat.jump_latest" => Some("Jump to latest".to_owned()),
        "ctrl.mode" => Some("Change harness mode".to_owned()),
        "ctrl.model" => Some("Change model".to_owned()),
        "ctrl.effort" => Some("Change reasoning effort".to_owned()),
        // `NativeChatComposerActions.tsx:190-196`: aria-label/tooltip "Stop the agent" or "Send".
        "ctrl.send" => Some(
            if state.busy() && state.composer().draft.trim().is_empty() {
                "Stop the agent".to_owned()
            } else {
                "Send".to_owned()
            },
        ),
        "worker.sheet.close" => Some("Close subagent details".to_owned()),
        "worker.sheet.scrim" => Some("Dismiss subagent details".to_owned()),
        key if key.starts_with("worker.sheet.stop.") => Some("Stop subagent".to_owned()),
        key if key.starts_with("resize.split") => Some("Drag to resize split".to_owned()),
        key if key.starts_with("dock.") && key.ends_with(".axis") => {
            Some("Toggle split orientation".to_owned())
        }
        key if key.starts_with("dock.") && key.ends_with(".close_group") => {
            Some("Close split pane".to_owned())
        }
        key if key.starts_with("dock.") && key.ends_with(".overflow") => {
            Some("More tabs".to_owned())
        }
        key if key.starts_with("msg.act.") => {
            let action = key.rsplit('.').next().unwrap_or("");
            match action {
                "copy" => Some("Copy message".to_owned()),
                "reply" => Some("Reply".to_owned()),
                "rewind" => Some("Rewind to here".to_owned()),
                "fork" => Some("Fork from this response".to_owned()),
                "edit" => Some("Edit and resend".to_owned()),
                "retry" => Some("Retry from this response".to_owned()),
                _ => None,
            }
        }
        key if key.starts_with("code.wrap.") => Some(if state.code_wrap(key) {
            "Disable line wrap".to_owned()
        } else {
            "Wrap lines".to_owned()
        }),
        key if key.starts_with("code.copy.") => Some("Copy code".to_owned()),
        key if key.starts_with("dock.") && key.ends_with(".terminal.copy") => {
            Some("Copy terminal output".to_owned())
        }
        key if key.starts_with("dock.") && key.ends_with(".terminal.restart") => {
            Some("Restart terminal".to_owned())
        }
        key if key.starts_with("dock.") && key.contains(".close.") => Some("Close tab".to_owned()),
        key if key.starts_with("tab.close.") => Some("Close tab".to_owned()),
        _ => None,
    }
}

pub(super) fn tooltip_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if state.input().context_menu.is_some() || !state.tooltip_ready() {
        return None;
    }
    let key = state.input().hovered?;
    let label = tooltip_label(state, key)?;
    // `ui/tooltip.tsx:112-114`: `rounded-md bg-foreground px-3 py-1.5 text-xs text-background`
    // (8px radius, 12px text on a 16px line, 28px tall, no border; labels via
    // `withShortcutHint`: "Label (⌘K)").
    let w = text_width(&label, FS_SMALL, false) + 24.0;
    let h = 28.0;
    let x = (state.input().pointer.0 + 12.0).clamp(4.0, (width - w - 4.0).max(4.0));
    let y = (state.input().pointer.1 + 18.0).clamp(4.0, (height - h - 4.0).max(4.0));
    Some(
        row()
            .key("tooltip")
            .size(Size::Fixed(w), Size::Fixed(h))
            .absolute(x, y)
            .layer(1)
            .fill(t().foreground)
            .radius(RADIUS_MD)
            .center()
            .child(fixed_label(&label, FS_SMALL, t().background, 16.0)),
    )
}
