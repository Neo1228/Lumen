//! Hover tooltips: the label for a control key and the overlay that shows it.

use crate::theme_tokens::{SPACE_LG, SPACE_SM};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    FS_CAPTION, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_MD, fg_text, muted, over, reading_height,
    reading_line,
};
use crate::view::widgets::{fixed_label, overlay_root};
use lumen_i18n::Arg;

pub(super) fn shortcut(letter: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{letter}")
    } else {
        format!("Ctrl+{letter}")
    }
}

/// "Go back (⌘[)": the label and the bound chord, omitting the chord when none is bound.
fn history_tooltip(state: &State, back: bool) -> String {
    let (id, label) = if back {
        ("history.back", tr("shell.rail.go_back"))
    } else {
        ("history.forward", tr("shell.rail.go_forward"))
    };
    with_shortcut(state, label, id)
}

/// `label` with the chord the keymap binds to `action`, or `label` alone when none is bound.
pub(in crate::view) fn with_shortcut(state: &State, label: String, action: &str) -> String {
    let chord = state.shortcut_label(action);
    if chord.is_empty() {
        label
    } else {
        tr_args(
            "sidebar_home.tip.with_shortcut",
            &[("label", Arg::Str(&label)), ("shortcut", Arg::Str(&chord))],
        )
    }
}

pub(in crate::view) fn tooltip_static_label(state: &State, key: &str) -> Option<String> {
    chrome_label(state, key)
        .or_else(|| status_label(state, key))
        .or_else(|| viewer_label(state, key))
        .or_else(|| chat_label(state, key))
        .or_else(|| surface_label(state, key))
        .unwrap_or_else(|| {
            crate::view::chat::tooltip::label(state, key)
                .or_else(|| crate::view::shell::tooltip::label(state, key))
        })
}

/// The rail, the sidebar and the tab menus.
fn chrome_label(state: &State, key: &str) -> Option<Option<String>> {
    Some(match key {
        // Explorer rows cut long names: the hover shows the whole path.
        key if key.starts_with("file.") || key.starts_with("dir.") => {
            key.split_once('.').map(|(_, path)| path.to_owned())
        }
        // The Settings working-directory row shortens the middle of a long path.
        key if key.ends_with("settings.row.workdir") => {
            Some(state.cwd().to_string_lossy().into_owned())
        }
        key if key.starts_with("onboarding.step.") => (|| {
            let index = key.rsplit('.').next()?.parse::<usize>().ok()?;
            let step = *crate::state::OnboardingStep::ALL.get(index)?;
            Some(crate::view::onboarding::step_name(step))
        })(),
        key if key.starts_with("provider.") => state
            .model_providers()
            .into_iter()
            .find(|(id, _)| key.strip_prefix("provider.") == Some(id.as_str()))
            .map(|(_, label)| label),
        "rail.workspaces" => Some(tr("overlays.sessions")),
        "rail.inbox" => Some(tr("overlays.inbox")),
        "rail.terminal" => Some(tr("overlays.terminal")),
        "rail.agents" => Some(tr("overlays.launch_agent")),
        "rail.split" => Some(tr("overlays.split_terminal")),
        "rail.settings" => Some(tr("overlays.settings")),
        key if key.ends_with("settings.close") => Some(tr("settings.close_settings")),
        "rail.tasks" => Some(tr("shell.rail.tasks")),
        "rail.automations" => Some(tr("shell.rail.automations")),
        "rail.more" => Some(tr("shell.rail.more")),
        "rail.reveal" => Some(tr("shell.rail.reveal")),
        "rail.usage" => Some(tr("shell.rail.usage")),
        "nav.history.back" => Some(history_tooltip(state, true)),
        "nav.history.forward" => Some(history_tooltip(state, false)),
        "workspaces.board" => Some(tr("shell.workspaces.board")),
        "sessions.more" => Some(tr("shell.sidebar.sessions")),
        key if key.starts_with("workspaces.repo.new.") => (|| {
            let index = key.rsplit('.').next()?.parse::<usize>().ok()?;
            let group = state.workspace_list_view().groups.into_iter().nth(index)?;
            Some(tr_args(
                "sidebar_home.tip.create_workspace_for",
                &[("name", Arg::Str(&group.name))],
            ))
        })(),
        "sidebar.checklist.open" => Some(tr("setup.title")),
        "sidebar.checklist.hide" => Some(tr("shell.sidebar.checklist_hide")),
        "usage.close" => Some(tr("shell.popovers.close_menu")),
        "nav.sidebar_toggle" | "sidebar.toggle" => Some(tr_args(
            "overlays.toggle_sidebar_key",
            &[("shortcut", Arg::Str(&shortcut("B")))],
        )),
        "nav.new" => Some(tr_args(
            "overlays.new_session_key",
            &[("shortcut", Arg::Str(&shortcut("N")))],
        )),
        "tab.new" => Some(tr("overlays.new_tab")),
        "newtab.create.terminal" => Some(tr("shell.newtab.create_terminal")),
        "newtab.create.browser" => Some(tr("shell.newtab.create_browser")),
        "newtab.create.file" => Some(tr("shell.newtab.create_file")),
        "newtab.create.chat" => Some(tr("shell.newtab.create_chat")),
        _ => return None,
    })
}

/// Status bar segments, ports, sections and inspector buttons.
fn status_label(state: &State, key: &str) -> Option<Option<String>> {
    Some(match key {
        "status.files" => Some(tr_args(
            "shell.status.cwd",
            &[("cwd", Arg::Str(&state.cwd_display()))],
        )),
        "status.usage" => Some(crate::view::shell::status::usage_status_tooltip(state)),
        "status.caffeinate" => {
            let mode = state.status_keepawake_mode();
            let label = match mode {
                crate::keepawake::KeepAwakeMode::Always => tr("shell.status.keepawake_always"),
                crate::keepawake::KeepAwakeMode::Busy => tr("shell.status.keepawake_busy"),
                crate::keepawake::KeepAwakeMode::Off => tr("shell.status.keepawake_off"),
            };
            Some(tr_args(
                "shell.status.caffeinate",
                &[("mode", Arg::Str(&label))],
            ))
        }
        "status.blame" => state
            .blame_chip()
            .map(|commit| tr_args("shell.status.open_commit", &[("commit", Arg::Str(&commit))])),
        "status.pet" => state.pet_segment_label().map(|text| {
            let label = if state.pet_visible() {
                tr("shell.status.hide_pet")
            } else {
                tr("shell.status.show_pet")
            };
            tr_args(
                "shell.status.pet_label",
                &[("label", Arg::Str(&label)), ("text", Arg::Str(&text))],
            )
        }),
        "status.resources" => Some(tr("shell.status.resources_title")),
        "status.ports" => Some(tr_args(
            "shell.status.listening_ports",
            &[("text", Arg::Str(&state.port_count().to_string()))],
        )),
        "status.ssh" => Some(tr("shell.status.ssh_title")),
        "status.accounts" => {
            let name = state.account_active_name();
            Some(tr_args(
                "shell.status.accounts",
                &[("name", Arg::Str(&name))],
            ))
        }
        "status.attention" => Some(tr("shell.status.attention_pill")),
        key if key.starts_with("ports.open.")
            || key.starts_with("ports.kill.")
            || key.starts_with("ports.openbtn.") =>
        {
            (|| {
                let index = key
                    .rsplit('.')
                    .next()
                    .and_then(|p| p.parse::<usize>().ok())?;
                let port = state.ports_view().get(index).map(|row| row.port)?;
                if key.starts_with("ports.kill.") {
                    Some(tr_args(
                        "shell.popovers.stop_port",
                        &[("port", Arg::Str(&port.to_string()))],
                    ))
                } else {
                    Some(tr_args(
                        "shell.popovers.open_port",
                        &[("port", Arg::Str(&port.to_string()))],
                    ))
                }
            })()
        }
        key if key.starts_with("section.") && key.ends_with(".toggle") => (|| {
            let slug = key
                .strip_prefix("section.")
                .and_then(|rest| rest.strip_suffix(".toggle"));
            let title = match slug {
                Some("agents") => tr("shell.sidebar.agents"),
                Some("activity") => tr("shell.sidebar.activity"),
                Some("workspaces") => tr("shell.workspaces.projects"),
                Some("sessions") => tr("shell.sidebar.sessions"),
                _ => return None,
            };
            Some(
                if state.sidebar_section_collapsed(match slug {
                    Some("agents") => crate::state::SidebarSection::Agents,
                    Some("activity") => crate::state::SidebarSection::Activity,
                    Some("workspaces") => crate::state::SidebarSection::Projects,
                    _ => crate::state::SidebarSection::Sessions,
                }) {
                    tr_args(
                        "shell.sidebar.expand_section",
                        &[("title", Arg::Str(&title))],
                    )
                } else {
                    tr_args(
                        "shell.sidebar.collapse_section",
                        &[("title", Arg::Str(&title))],
                    )
                },
            )
        })(),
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
        "workspaces.new" => Some(tr("overlays.new_workspace")),
        "workspaces.cleanup" => Some(tr("overlays.cleanup_workspaces")),
        "workspaces.sort" => Some(tr_args(
            "sidebar_home.tip.sort",
            &[(
                "value",
                Arg::Str(&lumen_i18n::tr_source(
                    state.workspace_list_view().sort.label(),
                )),
            )],
        )),
        "workspaces.group" => Some(tr_args(
            "sidebar_home.tip.group",
            &[(
                "value",
                Arg::Str(&lumen_i18n::tr_source(
                    state.workspace_list_view().group_by.label(),
                )),
            )],
        )),
        key if key.ends_with("terminal.quick") => Some(tr("overlays.quick_commands")),
        _ => return None,
    })
}

/// The file viewer, the inspector and the terminal buttons.
fn viewer_label(state: &State, key: &str) -> Option<Option<String>> {
    Some(match key {
        "viewer.back" => Some(tr("overlays.back_to_files")),
        "viewer.notebook.run_cell" => Some(tr("editor_files.notebook.run_cell")),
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
        "resize.left" | "resize.right" => Some(tr("overlays.drag_resize")),
        _ => return None,
    })
}

/// Chat, composer, subagent and dock controls.
fn chat_label(state: &State, key: &str) -> Option<Option<String>> {
    Some(match key {
        "chat.find.close" => Some(tr("overlays.close_find")),
        "chat.find.next" => Some(tr("overlays.next_match")),
        "chat.find.prev" => Some(tr("overlays.previous_match")),
        "chat.find.field" => Some(tr("overlays.find_in_chat")),
        "chat.jump_latest" => Some(tr("overlays.jump_latest")),
        "ctrl.mode" => Some(tr("permission.title")),
        "ctrl.model" => Some(tr("overlays.change_model")),
        "ctrl.effort" => Some(tr("overlays.change_effort")),
        // Name and tooltip: "Stop the agent" or "Send".
        "ctrl.send" => Some(
            if state.turn_is_here() && state.composer().draft.trim().is_empty() {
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
        _ => return None,
    })
}

/// Terminal, browser and editor chrome: full text for what can be shortened.
fn surface_label(state: &State, key: &str) -> Option<Option<String>> {
    Some(match key {
        // Terminal, browser and editor chrome: full text for anything that can be shortened.
        key if key.ends_with("terminal.title") => {
            Some(crate::view::terminal::terminal_title_tooltip(state))
        }
        key if key.ends_with("terminal.hint") => {
            Some(crate::view::terminal::terminal_hint_tooltip(state))
        }
        key if key.ends_with("terminal.cwd") => state.terminal_view().and_then(|view| view.cwd),
        key if key.ends_with("terminal.empty") || key.ends_with("terminal.empty.text") => {
            Some(tr("shell_ux.terminal.not_started"))
        }
        key if key.ends_with("terminal.search.field") => state
            .terminal_view()
            .and_then(|view| view.search.as_ref().map(|bar| bar.query.clone()))
            .filter(|query| !query.is_empty()),
        key if key.ends_with("terminal.search.summary") => state
            .terminal_view()
            .and_then(|view| view.search.as_ref().map(|bar| bar.summary.clone()))
            .filter(|summary| !summary.is_empty()),
        key if key.contains("terminal.tab.") => (|| {
            let index: usize = key.rsplit_once("terminal.tab.")?.1.parse().ok()?;
            let tab = state.terminal_tab_info().into_iter().nth(index)?;
            Some(if tab.exited {
                format!("{} · {}", tab.title, tr("terminal.exited"))
            } else {
                tab.title
            })
        })(),
        "browser.address" => {
            let address = state.browser().address.clone();
            (!address.is_empty()).then_some(address)
        }
        "browser.header.status" => Some(crate::state::browser_status_text(&state.browser().status)),
        key if key.starts_with("browser.tab.") => (|| {
            let index: usize = key.strip_prefix("browser.tab.")?.parse().ok()?;
            let target = state.browser().tabs.get(index)?.clone();
            Some(if target.title.trim().is_empty() {
                target.url
            } else {
                format!("{} — {}", target.title, target.url)
            })
        })(),
        "browser.preedit" => {
            let preedit = state.browser().preedit.clone();
            (!preedit.is_empty())
                .then(|| tr_args("browser.composition", &[("text", Arg::Str(&preedit))]))
        }
        "browser.download" => state
            .browser()
            .download_notice()
            .map(crate::state::browser_download_text),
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
        key if key.starts_with("editor.tab.") => (|| {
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
        })(),
        key if key.starts_with("viewer.breadcrumb.") => (|| {
            let index: usize = key.strip_prefix("viewer.breadcrumb.")?.parse().ok()?;
            state.breadcrumbs().into_iter().nth(index)
        })(),
        "viewer.path.prefix" | "viewer.path.name" => state
            .inspector()
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.clone()),
        "viewer.meta" => Some(crate::view::inspector::viewer_header::viewer_meta_note(
            state,
        )),
        key if key.starts_with("symbol.row.") => (|| {
            let index: usize = key.strip_prefix("symbol.row.")?.parse().ok()?;
            let picker = state.symbol_picker()?;
            let row = picker.rows.get(index)?;
            Some(format!("{} · {}", row.label, row.detail))
        })(),
        "bar.query" => state.editor_bar().map(|view| view.bar.query),
        "bar.replacement" => state.editor_bar().map(|view| view.bar.replacement),
        "bar.goto" => state.editor_bar().map(|view| view.bar.goto),
        "bar.rename" => state.editor_bar().map(|view| view.bar.query),
        key if key.starts_with("viewer.breadcrumb") => None,
        _ => return None,
    })
}

/// Rich notice-card tooltip content: a heading and a supporting line for truncated rows.
pub(super) fn tooltip_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    if state.input().context_menu.is_some() || !state.tooltip_ready() {
        return None;
    }
    let key = state.input().hovered?;
    let pointer = state.input().pointer;
    if let Some((heading, body)) = crate::view::widgets::tooltip::rich(state, key) {
        let w = 288.0_f32.min((width - 8.0).max(160.0));
        let inner_w = w - 24.0;
        let heading = fit_text(&heading, FS_SMALL, inner_w, true);
        let body_lines = wrap_to_width(&body, FS_CAPTION, inner_w, false);
        let h = 12.0 + 16.0 + 4.0 + body_lines.len() as f32 * LINE_H_SMALL;
        let below_y = pointer.1 + 18.0;
        let above = below_y + h + 4.0 > height;
        let x = (pointer.0 + 12.0).clamp(4.0, (width - w - 4.0).max(4.0));
        let raw_y = if above { pointer.1 - h - 14.0 } else { below_y };
        let y = raw_y.clamp(4.0, (height - h - 4.0).max(4.0));
        let arrow_x = (pointer.0 - 5.0).clamp(x + 6.0, (x + w - 16.0).max(x + 6.0));
        let arrow_y = if above { y + h - 6.0 } else { y - 4.0 };
        let mut tip_col = col()
            .size(Size::Grow(1.0), Size::Fixed(h - 12.0))
            .gap(0.0)
            .child(
                El::text(heading, FS_SMALL, fg_text())
                    .semibold()
                    .size(Size::Fixed(inner_w), Size::Fixed(LINE_H_SMALL)),
            )
            .child(row().size(Size::Grow(1.0), Size::Fixed(4.0)));
        for line in &body_lines {
            tip_col = tip_col.child(fixed_label(line, FS_CAPTION, muted(), LINE_H_SMALL));
        }
        let tip = row()
            .key("tooltip")
            .size(Size::Fixed(w), Size::Fixed(h))
            .absolute(x, y)
            .enter(tooltip_enter(above))
            .fill(t().surface_raised)
            .border(over(t().border, t().surface_raised), 1.0)
            .radius(RADIUS_MD)
            .padding(Edges::xy(SPACE_LG, SPACE_SM))
            .align(Align::Start)
            .child(tip_col);
        return Some(
            overlay_root(width, height).child(tip).child(
                El::icon(TOOLTIP_ARROW, ICON_SM, t().surface_raised)
                    .absolute(arrow_x, arrow_y)
                    .enter(tooltip_enter(above)),
            ),
        );
    }
    let label = crate::view::widgets::tooltip::label(state, key)?;
    // Full paths and commands are read here: hidden characters are shown.
    let label = lumen_core::visible::reveal_prose(&label);
    // Inverted colours, 8px corners, 12px text on a 16px line, 6px above and below, no border, at
    // most 320px wide with its padding.
    let lines = wrap_to_width(&label, FS_SMALL, 296.0, false);
    let widest = lines
        .iter()
        .map(|line| text_width_px(line, FS_SMALL, false))
        .fold(0.0_f32, f32::max);
    let w = (widest + 24.0).min(320.0);
    let h = reading_height(FS_SMALL, lines.len()) + 12.0;
    let below_y = pointer.1 + 18.0;
    let above = below_y + h + 4.0 > height;
    let x = (pointer.0 + 12.0).clamp(4.0, (width - w - 4.0).max(4.0));
    let raw_y = if above { pointer.1 - h - 14.0 } else { below_y };
    let y = raw_y.clamp(4.0, (height - h - 4.0).max(4.0));
    let arrow_x = (pointer.0 - 5.0).clamp(x + 6.0, (x + w - 16.0).max(x + 6.0));
    let arrow_y = if above { y + h - 6.0 } else { y - 4.0 };
    let mut text_col = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(reading_height(FS_SMALL, lines.len())),
        )
        .gap(0.0);
    let line_h = reading_line(FS_SMALL, lines.len());
    for line in &lines {
        text_col = text_col.child(fixed_label(line, FS_SMALL, t().surface, line_h));
    }
    let tip = row()
        .key("tooltip")
        .size(Size::Fixed(w), Size::Fixed(h))
        .absolute(x, y)
        .enter(tooltip_enter(above))
        .fill(t().text)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, SPACE_SM))
        .align(Align::Center)
        .child(text_col);
    Some(
        overlay_root(width, height).child(tip).child(
            El::icon(TOOLTIP_ARROW, ICON_SM, t().text)
                .absolute(arrow_x, arrow_y)
                .enter(tooltip_enter(above)),
        ),
    )
}

/// Tooltip motion: the popover enter and exit, sliding in from the side it opens on.
fn tooltip_enter(above: bool) -> lumen_framework::Enter {
    use crate::view::widgets::enter::{Side, popover};
    popover("tooltip", if above { Side::Top } else { Side::Bottom })
}

/// Small filled diamond behind a tooltip pointing back at the hovered control.
const TOOLTIP_ARROW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12" data-optical=""><rect x="3.4" y="3.4" width="6.8" height="6.8" rx="1.2" transform="rotate(45 6.8 6.8)" fill="currentColor"/></svg>"#;
