use crate::markdown::{Block, inline_spans};
use crate::state::{Msg, PickerKind, RoleKind};
use crate::tabs::TabKind;
use crate::view::chat::blocks::build_markdown_items;
use crate::view::chat::code::{code_fence_language_label, stable_key};
use crate::view::chat::inline::{
    InlineScanner, inline_line_width, rich_line, wrap_inline_to_width,
};
use crate::view::chat::layout::{CacheStats, TranscriptLayout, cache_reset, cache_stats};
use crate::view::chat::messages::msg_group_hovered;
use crate::view::chat::{build_items, slice_items};
use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::prelude::*;
use crate::view::text::{
    distribute_tab_widths, mono_width, short_time_ago, tab_desired_width, tab_title_width,
    text_width, wrap_code_line, wrap_code_line_count,
};
use crate::view::theme::fg_body;
use crate::view::view;
use lumen_framework::{Env, Runtime};

mod a11y;
mod a11y_tree;
mod agents_catalog;
mod app_menu;
mod bots;
mod chat;
mod chat_extras;
mod clicks;
mod composer;
mod contrast;
mod controls;
mod declutter;
mod determinism;
mod dock;
mod edge_menu_layout;
mod editor_chrome;
mod editor_lsp;
mod editor_tabs;
mod editor_webp;
mod fit_audit;
mod forge;
mod geometry;
mod hidden_text;
mod inline;
mod insights_pages;
mod ko_coverage;
mod layout_geometry;
mod min_window;
mod motion;
mod notes_onboarding;
mod orchestration_results;
mod overlays;
mod overlays_dialogs;
mod perf_budget;
mod pinch;
mod placeholders;
mod plugin_consent;
mod pressables;
mod queue_cards;
mod robustness;
mod rule_support;
mod screen_defects;
mod search;
mod settings_fit;
mod settings_inbox;
mod settings_panes;
mod settings_window;
mod shell;
mod shell_features;
mod shortcuts;
mod sidebar;
mod source_control;
mod sweeps;
mod table;
mod tailscale;
mod test_explorer;
mod token_guard;
mod transcript;
mod viewer_large;
mod wording;

fn window(view_h: f32, scroll_up: f32) -> crate::view::chat::layout::SliceWindow {
    crate::view::chat::layout::SliceWindow {
        view_h,
        scroll_up,
        origin: None,
    }
}

/// A scratch directory removed on drop (shared guard from `lumen_common::testutil`).
pub(super) use lumen_common::testutil::TestDir as TempDir;

/// The text-fit, layout and Korean-coverage findings fail a test on macOS only, so their renders
/// run only where they can fail: macOS, `LUMEN_STRICT_FIT=1`, or a suite's report variable.
fn pixel_checks_run(report_var: &str) -> bool {
    use lumen_common::proc::login_env::var_os;
    cfg!(target_os = "macos")
        || var_os("LUMEN_STRICT_FIT").is_some()
        || var_os(report_var).is_some()
}
/// No view test reads back what survives a power cut, and every `State` set-up saves several
/// times: skip the flush to the drive. Temporary file, rename and errors stay as shipped.
fn skip_disk_flush() {
    lumen_common::fs_atomic::skip_flush_for_tests();
}
fn temp_dir(name: &str) -> TempDir {
    skip_disk_flush();
    TempDir::with_prefix("lumen-view", name)
}

/// A new `State` over its own data directory.
fn fresh(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    (dir, state)
}

/// Wait out the background work a test's `State` started. Windows hands every child process the
/// test's own stdout and stderr, so a `git` or PowerShell child still running when the test
/// returns is reported as a leak.
fn finish_background_work(state: &mut State) {
    lumen_common::testutil::wait_for("background jobs to finish", || {
        state.tick();
        !state.has_pending_io()
    });
}

fn tree(state: State, width: f32, height: f32) -> String {
    lumen_framework::install_renderer_measure();
    let mut runtime = Runtime::new(state, view, (width, height), Env::default());
    runtime.frame(0.0);
    runtime.tree_text().to_owned()
}

/// Build a runtime over `state` at `size` and render one frame.
fn runtime_for(state: State, size: (f32, f32)) -> Runtime<State> {
    lumen_framework::install_renderer_measure();
    let mut runtime = Runtime::new(state, view, size, Env::default());
    runtime.frame(0.0);
    runtime
}

/// Left-click the element keyed `key` (pointer down and up at its centre) and render again.
/// Panics when no such element exists, so a renamed key fails its test.
fn click(runtime: &mut Runtime<State>, key: &str) {
    let text = runtime.tree_text().to_owned();
    let (x, y, w, h) = tree_rect(&text, &format!("key={key} "));
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    runtime.pointer_move(cx, cy);
    runtime.pointer_down(cx, cy);
    runtime.pointer_up(cx, cy);
    runtime.frame(0.0);
}

/// Click the row labelled `label` of the open context menu.
fn menu_click(runtime: &mut Runtime<State>, label: &str) {
    let key = runtime
        .state()
        .input()
        .context_menu
        .and_then(|menu| menu.key.clone())
        .expect("an open menu");
    let rows = runtime.state().context_menu_entries(&key);
    let index = rows
        .iter()
        .position(|row| row.label == label)
        .unwrap_or_else(|| panic!("no {label} row in {:?}", menu_labels(&rows)));
    click(runtime, &format!("context.item.{index}"));
}

fn menu_labels(rows: &[crate::state::MenuEntry]) -> Vec<&str> {
    rows.iter().map(|row| row.label.as_str()).collect()
}

/// First key in the rendered tree that starts with `prefix` (for rows keyed by an index or id).
fn first_key(runtime: &Runtime<State>, prefix: &str) -> Option<String> {
    runtime
        .tree_text()
        .split_whitespace()
        .filter_map(|token| token.strip_prefix("key="))
        .find(|key| key.starts_with(prefix))
        .map(str::to_owned)
}

/// Whether the tree line of `key` advertises a press handler (a disabled control has none).
fn is_pressable(runtime: &Runtime<State>, key: &str) -> bool {
    runtime
        .tree_text()
        .lines()
        .find(|line| line.contains(&format!("key={key} ")))
        .is_some_and(|line| line.contains("on_press"))
}

fn tree_rect(text: &str, needle: &str) -> (f32, f32, f32, f32) {
    let line = text
        .lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("missing {needle}"));
    let start = line.find('[').expect("rect start");
    let end = line.find(']').expect("rect end");
    let mut parts = line[start + 1..end].split_whitespace();
    let mut pos = parts.next().expect("pos").split(',');
    let x: f32 = pos.next().unwrap().parse().unwrap();
    let y: f32 = pos.next().unwrap().parse().unwrap();
    let mut size = parts.next().expect("size").split('x');
    let w: f32 = size.next().unwrap().parse().unwrap();
    let h: f32 = size.next().unwrap().parse().unwrap();
    (x, y, w, h)
}

fn texts_of(el: &El, out: &mut Vec<String>) {
    if let lumen_framework::NodeKind::Text(spec) = &el.kind {
        out.push(spec.content.clone());
    }
    for child in &el.children {
        texts_of(child, out);
    }
}

fn note(name: &str, detail: &str, status: &str) -> crate::state::ToolNote {
    crate::state::ToolNote {
        id: String::new(),
        parent: String::new(),
        name: name.into(),
        detail: detail.into(),
        status: status.into(),
        result: String::new(),
    }
}

/// A viewer over `lines` standing in for `path` (a real file is opened, then its content replaced).
fn viewer_state(name: &str, path: &str, lines: Vec<String>, preview: bool) -> (TempDir, State) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    // These helpers draw the viewer with the inspector's own functions.
    state.set_open_files_in_side_panel(true);
    // `ViewerState` is not exported: open a real file, then swap in the test's lines.
    let name = path.rsplit('/').next().unwrap_or(path);
    let _ = std::fs::write(dir.join(name), "seed\n");
    *state.raw().cwd = dir.to_path_buf();
    state.open_file(name);
    for _ in 0..200 {
        if state.inspector().viewer.is_some() {
            break;
        }
        state.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(state.inspector().viewer.is_some(), "the file opened");
    if let Some(viewer) = state.raw().viewer.as_mut() {
        viewer.path = path.into();
        viewer.is_binary = false;
        viewer.truncated = false;
        viewer.lines = std::sync::Arc::new(lines.into());
    }
    *state.raw().viewer_preview = preview;
    (dir, state)
}
