//! Hover tooltips: the label for a control key and the overlay that shows it.

use crate::state::i18n::Arg;
use crate::state::{CenterTab, PickerKind};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{text_width_px, wrap_to_width};
use crate::view::theme::{FS_SMALL, RADIUS_MD};
use crate::view::widgets::{fixed_label, overlay_root};

pub(super) fn shortcut(letter: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{letter}")
    } else {
        format!("Ctrl+{letter}")
    }
}

fn picker_row_tooltip(state: &State, key: &str) -> Option<String> {
    let rest = key
        .strip_prefix("quick.")
        .or_else(|| key.strip_prefix("jump."))?;
    let index = rest.parse::<usize>().ok()?;
    match state.picker().kind {
        PickerKind::Quick => state.picker().quick_results.get(index).cloned(),
        PickerKind::Jump => state
            .picker()
            .jump_results
            .get(index)
            .map(|entry| format!("{} — {}", entry.label, entry.detail)),
        _ => None,
    }
}

pub(super) fn tooltip_label(state: &State, key: &str) -> Option<String> {
    if let Some(label) = picker_row_tooltip(state, key) {
        return Some(label);
    }
    match key {
        key if key.starts_with("scm.") || key.starts_with("inspector.tab.") => {
            crate::view::inspector::source_control::tooltip(state, key)
        }
        key if key.contains("tasks.item.")
            || key.contains("pr.check.")
            || key.contains("checks.item.") =>
        {
            crate::view::forge_pages::row_tooltip(state, key)
        }
        // Explorer rows cut long names: the hover shows the whole path.
        key if key.starts_with("file.") || key.starts_with("dir.") => {
            key.split_once('.').map(|(_, path)| path.to_owned())
        }
        // The Settings working-directory row shortens the middle of a long path.
        key if key.ends_with("settings.row.workdir") => {
            Some(state.cwd().to_string_lossy().into_owned())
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
        "nav.search" => Some(if state.input().search.is_empty() {
            tr("shell.rail.search_placeholder")
        } else {
            state.input().search.to_owned()
        }),
        "inbox.toggle" => Some(tr("overlays.inbox")),
        "inspector.toggle" | "inspector.header.toggle" => Some(tr_args(
            "overlays.toggle_inspector_key",
            &[("shortcut", Arg::Str(&shortcut("I")))],
        )),
        "inspector.close" => Some(tr("overlays.close_inspector")),
        "files.refresh" => Some(tr("overlays.refresh_explorer")),
        "status.files" => Some(format!(
            "{} · {}",
            tr("overlays.show_files"),
            state.cwd_display()
        )),
        "status.ports" => Some(tr("overlays.listening_ports")),
        "status.blame" => state.blame_chip(),
        "status.pet" => Some(tr("overlays.show_pet")),
        "status.usage" => state.usage_label().or_else(|| Some(tr("overlays.usage"))),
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
        // Terminal, browser and editor chrome: full text for anything that can be shortened.
        key if key.ends_with("terminal.title") => {
            Some(crate::view::terminal::terminal_title_tooltip(state))
        }
        key if key.ends_with("terminal.hint") => {
            Some(crate::view::terminal::terminal_hint_tooltip(state))
        }
        key if key.ends_with("terminal.cwd") => {
            state.terminal_view().and_then(|view| view.cwd.clone())
        }
        key if key.ends_with("terminal.empty") || key.ends_with("terminal.empty.text") => {
            Some(tr("terminal.not_started"))
        }
        key if key.ends_with("terminal.search.field") => state
            .terminal_view()
            .and_then(|view| view.search.as_ref().map(|bar| bar.query.clone()))
            .filter(|query| !query.is_empty()),
        key if key.ends_with("terminal.search.summary") => state
            .terminal_view()
            .and_then(|view| view.search.as_ref().map(|bar| bar.summary.clone()))
            .filter(|summary| !summary.is_empty()),
        key if key.contains("terminal.tab.") => {
            let index: usize = key.rsplit_once("terminal.tab.")?.1.parse().ok()?;
            let tab = state.terminal_tab_info().into_iter().nth(index)?;
            Some(if tab.exited {
                format!("{} · {}", tab.title, tr("terminal.exited"))
            } else {
                tab.title
            })
        }
        "browser.address" => {
            let address = state.browser().address.clone();
            (!address.is_empty()).then_some(address)
        }
        "browser.header.title" => Some(state.browser().page_label()),
        "browser.header.status" => Some(state.browser().status.describe()),
        "browser.header.device" => Some(
            state
                .browser()
                .device
                .map(|id| tr_args("browser.device", &[("id", Arg::Str(id))]))
                .unwrap_or_else(|| tr("browser.desktop")),
        ),
        key if key.starts_with("browser.tab.") => {
            let index: usize = key.strip_prefix("browser.tab.")?.parse().ok()?;
            let target = state.browser().tabs.get(index)?.clone();
            Some(if target.title.trim().is_empty() {
                target.url
            } else {
                format!("{} — {}", target.title, target.url)
            })
        }
        "browser.preedit" => {
            let preedit = state.browser().preedit.clone();
            (!preedit.is_empty())
                .then(|| tr_args("browser.composition", &[("text", Arg::Str(&preedit))]))
        }
        "browser.download" => state
            .browser()
            .download_notice()
            .map(|download| download.label()),
        "browser.notice" => state
            .browser()
            .notice
            .clone()
            .filter(|notice| !notice.trim().is_empty()),
        "browser.find.summary" => {
            let summary = state.browser().find_summary();
            (!summary.is_empty()).then_some(summary)
        }
        "browser.logs.console" => Some(tr_args(
            "browser.console_count",
            &[("n", Arg::Usize(state.browser().console.len()))],
        )),
        "browser.logs.network" => Some(tr_args(
            "browser.network_count",
            &[("n", Arg::Usize(state.browser().network.len()))],
        )),
        key if key.starts_with("editor.tab.") => {
            let index: usize = key.strip_prefix("editor.tab.")?.parse().ok()?;
            let tab = state
                .editor_tabs()
                .into_iter()
                .find(|tab| tab.index == index)?;
            let mut label = format!("{} — {}", tab.title, tab.path);
            if tab.dirty {
                label.push_str(" · ");
                label.push_str(&tr("inspector.tabs.unsaved"));
            }
            Some(label)
        }
        key if key.starts_with("viewer.breadcrumb.") => {
            let index: usize = key.strip_prefix("viewer.breadcrumb.")?.parse().ok()?;
            state.breadcrumbs().into_iter().nth(index)
        }
        "viewer.path.prefix" | "viewer.path.name" => state
            .inspector()
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone()),
        "viewer.meta" => Some(crate::view::inspector::viewer_header::viewer_meta_note(
            state,
        )),
        "viewer.image.name" | "viewer.image.details" | "viewer.image.bar" => {
            let inspector = state.inspector();
            let viewer = inspector.viewer.as_ref()?;
            let mut label = viewer
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&viewer.path)
                .to_owned();
            let size = viewer.size;
            if let Some(note) = state.viewer_image_note() {
                label.push_str(" · ");
                label.push_str(&note);
            }
            label.push_str(" · ");
            label.push_str(&crate::view::text::format_bytes(size));
            Some(label)
        }
        key if key.starts_with("symbol.row.") => {
            let index: usize = key.strip_prefix("symbol.row.")?.parse().ok()?;
            let picker = state.symbol_picker()?;
            let row = picker.rows.get(index)?;
            Some(format!("{} · {}", row.label, row.detail))
        }
        "bar.query" => state.editor_bar().map(|view| view.bar.query),
        "bar.replacement" => state.editor_bar().map(|view| view.bar.replacement),
        "bar.goto" => state.editor_bar().map(|view| view.bar.goto),
        "bar.rename" => state.editor_bar().map(|view| view.bar.query),
        key if key.starts_with("viewer.breadcrumb") => None,
        _ => crate::view::chat::tooltip::label(state, key)
            .or_else(|| crate::view::shell::tooltip::label(state, key)),
    }
}

pub(super) fn tooltip_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if state.input().context_menu.is_some() || !state.tooltip_ready() {
        return None;
    }
    let key = state.input().hovered?;
    let label = tooltip_label(state, key)?;
    // `rounded-md bg-foreground px-3 py-1.5 text-xs text-background`: 8px radius, 12px text on a
    // 16px line, 12px vertical padding, no border. Long picker paths wrap to 360px.
    let lines = wrap_to_width(&label, FS_SMALL, 360.0, false);
    let widest = lines
        .iter()
        .map(|line| text_width_px(line, FS_SMALL, false))
        .fold(0.0_f32, f32::max);
    let w = (widest + 24.0).min(384.0);
    let h = lines.len() as f32 * 16.0 + 12.0;
    let pointer = state.input().pointer;
    let below_y = pointer.1 + 18.0;
    let above = below_y + h + 4.0 > height;
    let x = (pointer.0 + 12.0).clamp(4.0, (width - w - 4.0).max(4.0));
    let raw_y = if above { pointer.1 - h - 14.0 } else { below_y };
    let y = raw_y.clamp(4.0, (height - h - 4.0).max(4.0));
    let arrow_x = (pointer.0 - 5.0).clamp(x + 6.0, (x + w - 16.0).max(x + 6.0));
    let arrow_y = if above { y + h - 6.0 } else { y - 4.0 };
    let mut text_col = col()
        .size(Size::Grow(1.0), Size::Fixed(lines.len() as f32 * 16.0))
        .gap(0.0);
    for line in &lines {
        text_col = text_col.child(fixed_label(line, FS_SMALL, t().background, 16.0));
    }
    let tip = row()
        .key("tooltip")
        .size(Size::Fixed(w), Size::Fixed(h))
        .absolute(x, y)
        .fill(t().foreground)
        .radius(RADIUS_MD)
        .padding(Edges::xy(12.0, 6.0))
        .align(Align::Center)
        .child(text_col);
    Some(
        overlay_root(width, height)
            .child(tip)
            .child(El::icon(TOOLTIP_ARROW, 10.0, t().foreground).absolute(arrow_x, arrow_y)),
    )
}

/// Small filled diamond behind a tooltip pointing back at the hovered control.
const TOOLTIP_ARROW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12"><rect x="3.4" y="3.4" width="6.8" height="6.8" rx="1.2" transform="rotate(45 6.8 6.8)" fill="currentColor"/></svg>"#;
