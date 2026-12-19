//! Hover tooltips: the label for a control key and the overlay that shows it.

use crate::state::CenterTab;
use crate::state::i18n::Arg;
use crate::view::i18n::{tr, tr_args};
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
        "rail.workspaces" => Some(tr("overlays.sessions")),
        "rail.inbox" => Some(tr("overlays.inbox")),
        "rail.terminal" => Some(tr("overlays.terminal")),
        "rail.agents" => Some(tr("overlays.launch_agent")),
        "rail.split" => Some(tr("overlays.split_terminal")),
        "rail.settings" => Some(tr("overlays.settings")),
        "nav.sidebar_toggle" | "sidebar.toggle" => Some(tr_args(
            "overlays.toggle_sidebar_key",
            &[("shortcut", Arg::Str(&shortcut("B")))],
        )),
        "nav.new" | "tab.new" => Some(tr_args(
            "overlays.new_session_key",
            &[("shortcut", Arg::Str(&shortcut("N")))],
        )),
        "nav.settings" => Some(tr("overlays.settings")),
        "nav.search" => Some(tr("overlays.search_sessions")),
        "inbox.toggle" => Some(tr("overlays.inbox")),
        "inspector.toggle" | "inspector.header.toggle" => Some(tr_args(
            "overlays.toggle_inspector_key",
            &[("shortcut", Arg::Str(&shortcut("I")))],
        )),
        "inspector.close" => Some(tr("overlays.close_inspector")),
        "files.refresh" => Some(tr("overlays.refresh_explorer")),
        "status.files" => Some(tr("overlays.show_files")),
        "status.ports" => Some(tr("overlays.listening_ports")),
        "status.blame" => state.blame_chip(),
        "status.pet" => Some(tr("overlays.show_pet")),
        "status.usage" => Some(tr("overlays.usage")),
        "workspaces.new" => Some(tr("overlays.new_workspace")),
        "workspaces.cleanup" => Some(tr("overlays.cleanup_workspaces")),
        "workspaces.sort" => Some(state.workspace_list_view().sort.label().to_owned()),
        "workspaces.group" => Some(state.workspace_list_view().group_by.label().to_owned()),
        key if key.ends_with("terminal.quick") => Some(tr("overlays.quick_commands")),
        "viewer.back" => Some(tr("overlays.back_to_files")),
        "viewer.reload" => Some(tr("overlays.reload_file")),
        "viewer.find" => Some(tr_args(
            "overlays.find_in_file_key",
            &[("shortcut", Arg::Str(&shortcut("F")))],
        )),
        "viewer.copy" => Some(tr("overlays.copy_file")),
        "viewer.edit" => Some(tr("overlays.edit_file")),
        "viewer.save" => Some(
            if state.inspector().editor.is_some_and(|editor| editor.dirty) {
                tr("overlays.save_file")
            } else {
                tr("overlays.file_saved")
            },
        ),
        "viewer.preview" => Some(if state.inspector().viewer_preview {
            tr("overlays.show_source")
        } else {
            tr("overlays.preview_markdown")
        }),
        "inspector.wide" => Some(tr("overlays.toggle_inspector_width")),
        "tab.overflow" => Some(tr("overlays.more_tabs")),
        "terminal.copy" => Some(tr("overlays.copy_terminal")),
        "terminal.restart" => Some(tr("overlays.restart_terminal")),
        "terminal.chat" => {
            let split_mode = state.terminal_split_active()
                || (state.panels().split_terminal && state.panels().center_tab == CenterTab::Chat);
            Some(if split_mode {
                tr("overlays.close_split")
            } else {
                tr("overlays.back_to_chat")
            })
        }
        "resize.left" | "resize.right" => Some(tr("overlays.drag_resize")),
        "chat.find.close" => Some(tr("overlays.close_find")),
        "chat.find.next" => Some(tr("overlays.next_match")),
        "chat.find.prev" => Some(tr("overlays.previous_match")),
        "chat.find.field" => Some(tr("overlays.find_in_chat")),
        "chat.jump_latest" => Some(tr("overlays.jump_latest")),
        "ctrl.mode" => Some(tr("overlays.change_mode")),
        "ctrl.model" => Some(tr("overlays.change_model")),
        "ctrl.effort" => Some(tr("overlays.change_effort")),
        // `NativeChatComposerActions.tsx:190-196`: aria-label/tooltip "Stop the agent" or "Send".
        "ctrl.send" => Some(
            if state.busy() && state.composer().draft.trim().is_empty() {
                tr("overlays.stop_agent")
            } else {
                tr("overlays.send")
            },
        ),
        "worker.sheet.close" => Some(tr("overlays.close_subagent")),
        "worker.sheet.scrim" => Some(tr("overlays.dismiss_subagent")),
        key if key.starts_with("worker.sheet.stop.") => Some(tr("overlays.stop_subagent")),
        key if key.starts_with("resize.split") => Some(tr("overlays.drag_resize_split")),
        key if key.starts_with("dock.") && key.ends_with(".axis") => {
            Some(tr("overlays.toggle_split"))
        }
        key if key.starts_with("dock.") && key.ends_with(".close_group") => {
            Some(tr("overlays.close_split_pane"))
        }
        key if key.starts_with("dock.") && key.ends_with(".overflow") => {
            Some(tr("overlays.more_tabs"))
        }
        key if key.starts_with("msg.act.") => {
            let action = key.rsplit('.').next().unwrap_or("");
            match action {
                "copy" => Some(tr("overlays.copy_message")),
                "reply" => Some(tr("overlays.reply")),
                "rewind" => Some(tr("overlays.rewind")),
                "fork" => Some(tr("overlays.fork_response")),
                "edit" => Some(tr("overlays.edit_resend")),
                "retry" => Some(tr("overlays.retry_response")),
                _ => None,
            }
        }
        key if key.starts_with("code.wrap.") => Some(if state.code_wrap(key) {
            tr("overlays.unwrap_lines")
        } else {
            tr("overlays.wrap_lines")
        }),
        key if key.starts_with("code.copy.") => Some(tr("overlays.copy_code")),
        key if key.starts_with("dock.") && key.ends_with(".terminal.copy") => {
            Some(tr("overlays.copy_terminal"))
        }
        key if key.starts_with("dock.") && key.ends_with(".terminal.restart") => {
            Some(tr("overlays.restart_terminal"))
        }
        key if key.starts_with("dock.") && key.contains(".close.") => {
            Some(tr("overlays.close_tab"))
        }
        key if key.starts_with("tab.close.") => Some(tr("overlays.close_tab")),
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
