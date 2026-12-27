//! The right-hand inspector: file explorer, file viewer and editor, Markdown preview, debug panel.

mod agent_sessions;
pub(super) mod debug;
pub(super) mod diff;
mod diff_author;
pub(in crate::view) use diff_author::tooltip as diff_author_tooltip;
mod diff_image;
pub(super) mod diff_preview;
pub(super) mod files;
pub(super) mod fit_path;
pub(super) mod metrics;
pub(super) mod notes;
pub(super) mod search;
pub(super) mod source_control;
pub(super) mod source_control_bulk;
pub(super) mod source_control_field;
pub(super) mod source_control_history;
pub(super) mod source_control_icons;
pub(super) mod source_control_list;
pub(super) mod source_control_menus;
pub(super) mod source_control_pr;
pub(super) mod source_control_refs;
pub(super) mod source_control_scope;
pub(super) mod source_control_widgets;
pub(super) mod viewer;
pub(super) mod viewer_editor;
pub(super) mod viewer_editor_lsp;
pub(super) mod viewer_header;
pub(super) mod viewer_markdown;
pub(super) mod viewer_media;
mod viewer_minimap;
pub(super) mod viewer_notebook;
pub(super) mod viewer_pdf;
pub(super) mod viewer_table;
pub(super) mod viewer_tabs;

use crate::view::inspector::files::{
    inspector_files_body, inspector_files_header, inspector_path_row,
};
use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::inspector::viewer_header::inspector_viewer_header;
use crate::view::prelude::*;
use crate::view::theme::{FS_TINY, edges, muted};
use crate::view::theme::{divider_strong, inspector_surface, over};
use crate::view::widgets::fixed_label;
use crate::view::widgets::hairline;

pub(super) fn inspector(state: &State, width: f32, height: f32) -> El {
    let Some(chat) = state.active_remote_chat() else {
        return inspector_tabs(state, width, height);
    };
    // The tabs below read this computer's folder; say so beside a host chat.
    let text = crate::view::i18n::tr_args(
        "terminal_browser.remote.local_here",
        &[("host", crate::state::i18n::Arg::Str(&chat.label))],
    );
    let lines = crate::view::text::wrap_to_width(&text, FS_TINY, width - 16.0, false);
    let banner_h = lines.len() as f32 * 16.0 + 8.0;
    let mut banner = col()
        .key("inspector.remote_banner")
        .size(Size::Fixed(width), Size::Fixed(banner_h))
        .padding(edges(8.0, 4.0, 8.0, 4.0))
        .fill(inspector_surface());
    for line in lines {
        banner = banner.child(fixed_label(&line, FS_TINY, muted(), 16.0));
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(banner)
        .child(inspector_tabs(state, width, height - banner_h))
}

fn inspector_tabs(state: &State, width: f32, height: f32) -> El {
    let mut panel = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(inspector_surface())
        .clip();
    if state.forge_checks().open {
        panel = panel
            .child(inspector_files_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(crate::view::forge_checks::inspector_checks_header(
                state, width,
            ))
            .child(hairline(divider_strong(), 1.0))
            .child(crate::view::forge_checks::inspector_checks_body(
                state,
                width,
                (height - 72.0).max(80.0),
            ));
    } else if state.viewer_in_inspector() {
        panel = panel
            .child(inspector_viewer_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(inspector_viewer_body(
                state,
                width,
                (height - 75.0).max(80.0),
            ));
    } else if state.inspector_tab() == crate::state::InspectorTab::Plugins
        && !state.plugin_dock_panels().is_empty()
    {
        panel = panel
            .child(inspector_files_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(crate::view::plugin_page::plugin_dock_body(
                state,
                width,
                (height - 36.0).max(80.0),
            ));
    } else if state.inspector_tab() == crate::state::InspectorTab::Agents {
        panel = panel
            .child(inspector_files_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(agent_sessions::inspector_sessions_body(
                state,
                width,
                (height - 36.0).max(80.0),
            ));
    } else if state.inspector_tab() == crate::state::InspectorTab::Notes {
        panel = panel
            .child(inspector_files_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(notes::inspector_notes_body(
                state,
                width,
                (height - 36.0).max(80.0),
            ));
    } else if state.inspector_tab() == crate::state::InspectorTab::SourceControl {
        panel = panel
            .child(inspector_files_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(source_control::inspector_source_control(
                state,
                width,
                (height - 36.0).max(80.0),
            ));
    } else if state.inspector_tab() == crate::state::InspectorTab::Search {
        panel = panel
            .child(inspector_files_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(search::inspector_search_body(
                state,
                width,
                (height - 36.0).max(80.0),
            ));
    } else {
        panel = panel
            .child(inspector_files_header(state, width))
            .child(hairline(divider_strong(), 1.0))
            .child(inspector_path_row(state, width))
            .child(inspector_files_body(
                state,
                width,
                (height - 64.0).max(80.0),
            ));
    }
    // main.css:2426 `[data-shell-card] [data-right-sidebar-open] > :first-child { border-left: 1px
    // solid var(--worktree-sidebar-section-divider) }` (`--sidebar-seam-border` is `none`): a
    // left edge only, painted over the shell frame, never a four-sided panel border.
    panel.child(
        col()
            .size(Size::Fixed(1.0), Size::Fixed(height))
            .fill(over(t().worktree_sidebar_section_divider, t().shell_frame))
            .absolute(0.0, 0.0),
    )
}
