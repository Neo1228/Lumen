//! Click probes for controls that copy, close, split or configure: each test presses the keyed
//! element in the rendered tree and checks what reached the state or the (injected) clipboard.

use std::cell::RefCell;
use std::rc::Rc;

use super::bench::viewer_state;
use super::*;
use crate::state::{CenterTab, Clipboard};

/// Records every copy instead of touching the system clipboard.
#[derive(Clone, Default)]
struct Recorder(Rc<RefCell<Vec<String>>>);

impl Clipboard for Recorder {
    fn set_text(&self, text: &str) -> bool {
        self.0.borrow_mut().push(text.to_owned());
        true
    }
}

impl Recorder {
    fn texts(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

fn fresh(name: &str) -> (TempDir, State, Recorder) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let recorder = Recorder::default();
    state.set_clipboard_backend(Box::new(recorder.clone()));
    (dir, state, recorder)
}

const WIDE: (f32, f32) = (1512.0, 948.0);

fn keys_of(runtime: &Runtime<State>) -> Vec<String> {
    runtime
        .tree_text()
        .split_whitespace()
        .filter_map(|token| token.strip_prefix("key="))
        .map(str::to_owned)
        .collect()
}

#[test]
fn viewer_copy_puts_the_file_on_the_clipboard() {
    let lines = vec!["first".to_owned(), "second".to_owned()];
    let (_dir, mut state) = viewer_state("click-viewer-copy", "notes.txt", lines, false);
    let recorder = Recorder::default();
    state.set_clipboard_backend(Box::new(recorder.clone()));
    let mut runtime = runtime_for(state, (1568.0, 1005.0));
    click(&mut runtime, "viewer.copy");
    assert_eq!(recorder.texts(), ["first\nsecond"]);
    assert_eq!(runtime.state().status(), "Copied file");
}

#[test]
fn code_block_copy_puts_the_source_on_the_clipboard() {
    let (_dir, mut state, recorder) = fresh("click-code-copy");
    state.new_session();
    let index = state.active_index();
    state.raw().sessions[index].messages.push(Msg::assistant(
        "Here you go:\n\n```rust\nfn main() {}\n```\n",
    ));
    let mut runtime = runtime_for(state, WIDE);
    let key = first_key(&runtime, "code.copy.").expect("a code block copy button");
    click(&mut runtime, &key);
    assert_eq!(recorder.texts().len(), 1);
    assert!(
        recorder.texts()[0].contains("fn main() {}"),
        "{:?}",
        recorder.texts()
    );
}

#[test]
fn composer_footer_chips_copy_the_folder_and_the_branch() {
    let (dir, mut state, recorder) = fresh("click-footer");
    let _ = std::fs::create_dir_all(dir.join(".git"));
    let _ = std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/feature/menus\n");
    *state.raw().cwd = dir.to_path_buf();
    // The branch is read off the UI thread: tick until it is cached.
    for _ in 0..400 {
        if state.workspace_branch().is_some() {
            break;
        }
        state.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(state.workspace_branch().as_deref(), Some("feature/menus"));
    let mut runtime = runtime_for(state, WIDE);
    click(&mut runtime, "composer.footer.folder");
    click(&mut runtime, "composer.footer.branch");
    let texts = recorder.texts();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(!texts[0].contains("feature"), "folder chip: {texts:?}");
    assert_eq!(texts[1], "feature/menus");
    assert_eq!(runtime.state().status(), "Copied workspace");
}

#[test]
fn terminal_copy_goes_through_the_clipboard() {
    let (_dir, state, recorder) = fresh("click-terminal-copy");
    let mut runtime = runtime_for(state, WIDE);
    click(&mut runtime, "rail.more");
    click(&mut runtime, "context.item.0");
    click(&mut runtime, "terminal.copy");
    assert_eq!(recorder.texts().len(), 1, "one copy of the screen text");
    assert_eq!(runtime.state().status(), "Copied terminal output");
}

#[test]
fn window_buttons_request_their_window_command() {
    use lumen_framework::WindowCommand;
    let (_dir, state, _recorder) = fresh("click-window");
    let mut runtime = runtime_for(state, WIDE);
    // macOS draws traffic lights whose green button is full screen; elsewhere the zoom button
    // toggles maximise. Both share the keys.
    let zoom = if cfg!(target_os = "macos") {
        WindowCommand::ToggleFullscreen
    } else {
        WindowCommand::ToggleMaximize
    };
    for (key, expected) in [
        ("window.minimize", WindowCommand::Minimize),
        ("window.maximize", zoom),
        ("window.close", WindowCommand::Close),
    ] {
        click(&mut runtime, key);
        assert_eq!(
            runtime.state_mut().take_window_command(),
            Some(expected),
            "{key}"
        );
    }
}

fn settings_runtime(mut state: State) -> Runtime<State> {
    // Tall enough for the extension rows to sit inside the page (the view lays out the state's
    // viewport, so it must be told too).
    state.handle_resize(1512.0, 2600.0);
    runtime_for(state, (1512.0, 2600.0))
}

#[test]
fn settings_diagnostics_button_starts_a_run() {
    let (_dir, mut state, _recorder) = fresh("click-diag");
    state.show_settings_pane(crate::state::SettingsPane::Advanced);
    let mut runtime = settings_runtime(state);
    click(&mut runtime, "settings.diag");
    assert_eq!(runtime.state().status(), "Running diagnostics…");
}

#[test]
fn settings_plugin_buttons_trust_and_enable() {
    let (dir, mut state, _recorder) = fresh("click-plugin");
    let plugin = dir.join("plugins/acme");
    let _ = std::fs::create_dir_all(&plugin);
    let _ = std::fs::write(
        plugin.join("lumen-plugin.json"),
        r#"{"name":"Acme","version":"1.0.0","description":"Acme tools","permissions":[]}"#,
    );
    state.handle_command("/plugins reload");
    state.settle_jobs();
    assert_eq!(state.extensions().plugins.len(), 1, "{}", state.status());
    state.show_settings_pane(crate::state::SettingsPane::Plugins);
    let mut runtime = settings_runtime(state);
    assert!(!runtime.state().extensions().plugins[0].trusted);
    click(&mut runtime, "settings.plugin.trust.acme");
    runtime.state_mut().settle_jobs();
    assert!(runtime.state().extensions().plugins[0].trusted);
    let enabled = runtime.state().extensions().plugins[0].enabled;
    click(&mut runtime, "settings.plugin.toggle.acme");
    runtime.state_mut().settle_jobs();
    assert_ne!(runtime.state().extensions().plugins[0].enabled, enabled);
    click(&mut runtime, "settings.plugin.trust.acme");
    runtime.state_mut().settle_jobs();
    assert!(!runtime.state().extensions().plugins[0].trusted, "untrust");
}

fn state_with_automation(name: &str) -> (TempDir, State, String) {
    let (dir, mut state, _recorder) = fresh(name);
    state.handle_command("/automate add nightly --schedule daily@09:30 --prompt check");
    assert_eq!(
        state.extensions().automations.items.len(),
        1,
        "{}",
        state.status()
    );
    let id = state.extensions().automations.items[0].id.clone();
    state.show_settings_pane(crate::state::SettingsPane::Automations);
    (dir, state, id)
}

#[test]
fn settings_automation_buttons_toggle_and_remove() {
    let (_dir, state, id) = state_with_automation("click-auto");
    let enabled = state.extensions().automations.items[0].enabled;
    let mut runtime = settings_runtime(state);
    click(&mut runtime, &format!("settings.auto.toggle.{id}"));
    assert_ne!(
        runtime.state().extensions().automations.items[0].enabled,
        enabled
    );
    // The first press arms the button, the second removes the automation.
    click(&mut runtime, &format!("settings.auto.remove.{id}"));
    assert_eq!(runtime.state().extensions().automations.items.len(), 1);
    click(&mut runtime, &format!("settings.auto.remove.{id}"));
    assert!(runtime.state().extensions().automations.items.is_empty());
}

#[test]
fn settings_automation_run_button_runs_it_now() {
    let (_dir, state, id) = state_with_automation("click-auto-run");
    let before = state.status().to_owned();
    let mut runtime = settings_runtime(state);
    click(&mut runtime, &format!("settings.auto.run.{id}"));
    assert_ne!(runtime.state().status(), before, "Run reports its outcome");
}

#[test]
fn settings_project_button_activates_and_deactivates() {
    let (_dir, mut state, _recorder) = fresh("click-project");
    state.handle_command("/project add atlas");
    assert_eq!(
        state.extensions().projects.projects.len(),
        1,
        "{}",
        state.status()
    );
    let id = state.extensions().projects.projects[0].id.clone();
    state.show_settings_pane(crate::state::SettingsPane::Projects);
    let mut runtime = settings_runtime(state);
    click(&mut runtime, &format!("settings.project.use.{id}"));
    assert_eq!(
        runtime.state().extensions().projects.active.as_deref(),
        Some(id.as_str())
    );
    click(&mut runtime, &format!("settings.project.use.{id}"));
    assert_eq!(runtime.state().extensions().projects.active, None);
}

// ---- context-menu actions ---------------------------------------------------------------

/// Open the menu on `key`, render it and press the row labelled `label`.
fn press_menu_row(runtime: &mut Runtime<State>, key: &str, label: &str) {
    runtime
        .state_mut()
        .handle_context(300.0, 200.0, Some(key.into()));
    runtime.frame(0.0);
    let index = runtime
        .state()
        .context_menu_entries(key)
        .iter()
        .position(|row| row.label == label)
        .unwrap_or_else(|| panic!("no `{label}` row in the menu of {key}"));
    click(runtime, &format!("context.item.{index}"));
    assert!(
        runtime.state().input().context_menu.is_none(),
        "pressing `{label}` closes the menu"
    );
}

fn session_tab_keys(runtime: &Runtime<State>) -> Vec<String> {
    keys_of(runtime)
        .into_iter()
        .filter(|key| key.starts_with("tab.session."))
        .collect()
}

fn pane_tab_key(runtime: &Runtime<State>) -> Option<String> {
    keys_of(runtime)
        .into_iter()
        .find(|key| key.starts_with("dock.") && key.contains(".tab.session."))
}

#[test]
fn primary_tab_menu_closes_splits_and_creates() {
    let (_dir, mut state, _recorder) = fresh("click-tab-menu");
    state.new_session();
    state.new_session();
    let mut runtime = runtime_for(state, WIDE);
    let tab = session_tab_keys(&runtime).remove(0);
    let before = session_tab_keys(&runtime).len();
    press_menu_row(&mut runtime, &tab, "Close tab");
    assert!(
        session_tab_keys(&runtime).len() < before,
        "Close tab closed it"
    );

    let count = runtime.state().sessions().len();
    press_menu_row(&mut runtime, &tab, "New session");
    assert_eq!(runtime.state().sessions().len(), count + 1);

    let tab = session_tab_keys(&runtime).remove(0);
    press_menu_row(&mut runtime, &tab, "Open in split horizontally");
    assert!(
        pane_tab_key(&runtime).is_some(),
        "the split pane renders its own tab"
    );
}

#[test]
fn pane_tab_menu_moves_to_primary_and_closes_the_pane() {
    let (_dir, mut state, _recorder) = fresh("click-pane-menu");
    state.new_session();
    state.new_session();
    let mut runtime = runtime_for(state, WIDE);
    let tab = session_tab_keys(&runtime).remove(0);
    press_menu_row(&mut runtime, &tab, "Open in split vertically");
    let pane_tab = pane_tab_key(&runtime).expect("a tab inside the split pane");
    press_menu_row(&mut runtime, &pane_tab, "Move to primary pane");
    if let Some(pane_tab) = pane_tab_key(&runtime) {
        press_menu_row(&mut runtime, &pane_tab, "Close pane");
    }
    assert!(pane_tab_key(&runtime).is_none(), "no pane tab is left");
}

#[test]
fn app_menu_rows_toggle_the_panels() {
    let (_dir, state, _recorder) = fresh("click-app-menu");
    let mut runtime = runtime_for(state, WIDE);
    let sidebar = runtime.state().panels().sidebar_open;
    press_menu_row(&mut runtime, "viewer.line.1", "Toggle sidebar");
    assert_ne!(runtime.state().panels().sidebar_open, sidebar);
    let inspector = runtime.state().panels().inspector_open;
    press_menu_row(&mut runtime, "viewer.line.1", "Toggle inspector");
    assert_ne!(runtime.state().panels().inspector_open, inspector);
    press_menu_row(&mut runtime, "viewer.line.1", "Settings");
    assert_eq!(runtime.state().panels().center_tab, CenterTab::Settings);
}

#[test]
fn a_disabled_menu_row_is_inert_and_the_active_row_roves() {
    let (_dir, mut state, _recorder) = fresh("click-disabled-row");
    state.new_session();
    let id = state.sessions()[state.active_index()].id.clone();
    let index = state.active_index();
    state.raw().sessions[index]
        .messages
        .push(Msg::user("question"));
    let mut runtime = runtime_for(state, WIDE);
    let key = format!("msg.hit.0.{id}.row");
    runtime.state_mut().handle_context(300.0, 200.0, Some(key));
    runtime.frame(0.0);
    // A user message cannot be forked: the row renders but has no press handler.
    assert!(is_pressable(&runtime, "context.item.2"));
    assert!(!is_pressable(&runtime, "context.item.3"));
    // Before a key every enabled row is focusable; after Down only the active row is.
    let focusable = |runtime: &Runtime<State>, key: &str| {
        runtime
            .tree_text()
            .lines()
            .find(|line| line.contains(&format!("key={key} ")))
            .is_some_and(|line| line.contains("focusable"))
    };
    assert!(focusable(&runtime, "context.item.1"));
    runtime
        .state_mut()
        .handle_key(lumen_framework::KeyInput::Down);
    runtime.frame(0.0);
    assert!(focusable(&runtime, "context.item.0"));
    assert!(!focusable(&runtime, "context.item.1"), "roving focus");
    assert!(
        runtime.tree_text().contains("role=menu"),
        "the panel is a menu"
    );
}

#[test]
fn tab_overflow_pages_to_the_next_tab() {
    let (_dir, mut state, _recorder) = fresh("click-overflow");
    for _ in 0..14 {
        state.new_session();
    }
    let mut runtime = runtime_for(state, (900.0, 640.0));
    assert!(is_pressable(&runtime, "tab.overflow"), "many tabs overflow");
    let before = runtime.state().active_index();
    click(&mut runtime, "tab.overflow");
    assert_ne!(
        runtime.state().active_index(),
        before,
        "cycled to another tab"
    );
}

#[test]
fn sidebar_rows_drawn_match_the_slots_the_scroll_clamp_uses() {
    for size in [(900.0, 640.0), (1512.0, 948.0), (1568.0, 1005.0)] {
        let (_dir, mut state, _recorder) = fresh("click-sidebar-plan");
        for _ in 0..30 {
            state.new_session();
        }
        state.handle_resize(size.0, size.1);
        let slots = state.current_sidebar_plan().session_slots;
        assert_eq!(
            state.current_sidebar_plan(),
            state.sidebar_plan(state.sidebar_height())
        );
        let runtime = runtime_for(state, size);
        let rows = keys_of(&runtime)
            .into_iter()
            .filter(|key| key.starts_with("session."))
            .count();
        assert_eq!(rows, slots, "rows drawn == slots at {size:?}");
    }
}
