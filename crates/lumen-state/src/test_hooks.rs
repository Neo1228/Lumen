//! Hooks other crates' tests need to drive `State` deterministically.
//! Compiled only for this crate's tests and under the `test-support` feature.
//!
//! Every hook reaches its state through the code paths the app uses (real plugin discovery,
//! the automation/project stores, the pointer handlers, a real PTY) so a view golden recorded
//! through a hook keeps meaning something after `State` internals move.

use std::time::{Duration, Instant};

use lumen_core::tabs::{TabKind, TabModel};
use lumen_core::workbench::Workbench;

use crate::State;
use crate::model::Session;
use crate::types::PickerKind;

/// Waits for this process's jobs and counted threads when a `State` under test goes: its folder
/// goes next, and nothing may still be writing into it. The app does not wait, so that quitting
/// stays immediate.
#[derive(Debug, Default)]
pub(crate) struct JobsEnd {
    leave_running: bool,
}

impl State {
    /// Quit without waiting for the job threads. The test then ends them itself.
    pub fn quit_as_the_app_does(mut self) {
        self.jobs_end.leave_running = true;
    }
}

impl Drop for JobsEnd {
    fn drop(&mut self) {
        if !self.leave_running && !std::thread::panicking() {
            let ended = lumen_core::jobs::wait_idle(lumen_common::testutil::CEILING);
            assert!(ended.is_ok(), "after its State went: {ended:?}");
        }
    }
}

impl State {
    /// The state `build` makes, with its session store, its share of the phone snapshot and its
    /// draft kept in memory: none of them is written, now or when it goes. For a state that is
    /// only drawn. Whatever reads a state's files back (persistence, restart, recovery, a second
    /// window, a phone) needs a state that saves.
    pub fn unsaved(build: impl FnOnce() -> Self) -> Self {
        struct Building;
        impl Drop for Building {
            fn drop(&mut self) {
                crate::persist::BUILDS_UNSAVED.set(false);
            }
        }
        crate::persist::BUILDS_UNSAVED.set(true);
        let _building = Building;
        build()
    }
}

/// Direct access to presentation fields the app only changes through input handlers. View tests
/// set a precise state with it; it exists only with the `test-support` feature.
#[derive(Debug)]
pub struct RawFields<'a> {
    pub sessions: &'a mut Vec<Session>,
    pub cwd: &'a mut std::path::PathBuf,
    pub theme_dark: &'a mut bool,
    pub scroll_up: &'a mut f32,
    pub picker: &'a mut PickerKind,
    pub picker_query: &'a mut String,
    pub picker_index: &'a mut usize,
    pub settings_scroll: &'a mut f32,
    pub sidebar_open: &'a mut bool,
    pub inspector_open: &'a mut bool,
    pub sidebar_scroll: &'a mut usize,
    pub viewer_scroll: &'a mut f32,
    pub viewer_preview: &'a mut bool,
    pub hovered: &'a mut Option<String>,
    pub sample_data: &'a mut bool,
    pub pointer: &'a mut (f32, f32),
    pub viewer: &'a mut Option<crate::types::ViewerState>,
    pub expanded_details: &'a mut std::collections::HashSet<String>,
}

impl State {
    /// Mutable access to presentation fields (see [`RawFields`]).
    pub fn raw(&mut self) -> RawFields<'_> {
        RawFields {
            sessions: &mut self.chats.sessions,
            cwd: &mut self.ws.cwd,
            theme_dark: &mut self.app.theme_dark,
            scroll_up: &mut self.transcript.scroll_up,
            picker: &mut self.palette.picker,
            picker_query: &mut self.palette.picker_query,
            picker_index: &mut self.palette.picker_index,
            settings_scroll: &mut self.layout.settings_scroll,
            sidebar_open: &mut self.layout.sidebar_open,
            inspector_open: &mut self.layout.inspector_open,
            sidebar_scroll: &mut self.layout.sidebar_scroll,
            viewer_scroll: &mut self.preview.viewer_scroll,
            viewer_preview: &mut self.preview.viewer_preview,
            hovered: &mut self.frame.hovered,
            sample_data: &mut self.host.sample_data,
            pointer: &mut self.frame.pointer,
            viewer: &mut self.preview.viewer,
            expanded_details: &mut self.transcript.expanded_details,
        }
    }

    /// Behave like a machine where a model is connected, whatever this one has: the bundled
    /// model list is offered and one gateway model is selected.
    #[cfg(any(test, feature = "test-support"))]
    pub fn assume_connected(&mut self) {
        self.host.scene_fixed = true;
        "opengateway".clone_into(&mut self.models.provider);
        "deepseek/deepseek-v4.1-flash-eco".clone_into(&mut self.models.model);
    }

    /// Behave like a machine with no CLI, key or local server, whatever this one has.
    #[cfg(any(test, feature = "test-support"))]
    pub fn forget_connections(&mut self) {
        let mut registry = lumen_provider::ProviderRegistry::discover();
        registry.retain_models(|_| false);
        self.models.providers = std::sync::Arc::new(registry);
        self.models.provider.clear();
        self.models.model.clear();
    }

    /// Run the named `lumen --scene` builder (`"approval"`, `"worker"`, `"jump"`, ...).
    /// Returns false for an unknown name.
    pub fn apply_scene(&mut self, name: &str) -> bool {
        match crate::scenes().iter().find(|(scene, _)| *scene == name) {
            Some((_, build)) => {
                self.begin_scene();
                build(self);
                true
            }
            None => false,
        }
    }

    /// Replace the command of the first request waiting for approval (the `approval` scene).
    pub fn set_waiting_command(&mut self, command: &str) {
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock()
            && let Some(pending) = inner.pending.first_mut()
        {
            std::sync::Arc::make_mut(pending).detail = command.to_owned();
        }
    }

    /// Open `tab` in a new split along `axis` (dock tests).
    pub fn split_tab(&mut self, tab: TabKind, axis: lumen_core::dock::SplitAxis) {
        self.open_tab_in_split(tab, axis);
    }

    /// Host accessibility flags for robustness sweeps (reduced motion and high contrast).
    pub fn set_os_accessibility(&mut self, reduce_motion: bool, high_contrast: bool) {
        self.set_os_reduce_motion(reduce_motion);
        self.set_os_high_contrast(high_contrast);
    }

    /// A live PTY on screen: a scripted program prints fixed coloured text and stays alive.
    /// Returns false when no PTY can be spawned here (the caller should skip its scenario).
    #[cfg(unix)]
    pub fn seed_live_terminal(&mut self) -> bool {
        use std::os::unix::fs::PermissionsExt;
        let script = self.host.data_dir.join("golden-terminal.sh");
        let body = "#!/bin/sh\nprintf '\\033[32mready\\033[0m $ cargo test\\r\\n   Compiling lumen v0.1.0\\r\\n\\033[1;31merror\\033[0m: build\\r\\n$ '\nexec sleep 30\n";
        let _ = std::fs::create_dir_all(&self.host.data_dir);
        if std::fs::write(&script, body).is_err() {
            return false;
        }
        let _ = std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755));
        let Some(program) = script.to_str() else {
            return false;
        };
        let cwd = self.host.data_dir.clone();
        let Ok(session) =
            lumen_terminal::terminal::TerminalSession::spawn_program(&cwd, program, 20, 80)
        else {
            return false;
        };
        self.terms.term.session = Some(session);
        self.show_tab(TabKind::Terminal);
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            self.tick();
            let shown = self.terms.term.session.as_ref().is_some_and(|terminal| {
                terminal
                    .lines()
                    .iter()
                    .any(|line| line.starts_with("error"))
            });
            if shown {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }
}

impl State {
    /// Show `center` in the centre pane the way navigation does (view and input tests).
    pub fn show_center(&mut self, center: crate::types::CenterTab) {
        use crate::types::CenterTab;
        let tab = match center {
            CenterTab::Settings => return self.route_to_page(crate::PageKind::Settings),
            CenterTab::Inbox => return self.route_to_page(crate::PageKind::Inbox),
            CenterTab::Tasks => return self.route_to_page(crate::PageKind::Tasks),
            CenterTab::Terminal => TabKind::Terminal,
            CenterTab::PullRequest => TabKind::PullRequest,
            CenterTab::Diff => TabKind::Diff,
            CenterTab::Browser => TabKind::Browser,
            // A buffer tab needs its path: show the foreground buffer, or leave the centre alone.
            CenterTab::Editor => match self
                .preview
                .viewer
                .as_ref()
                .map(|viewer| viewer.path.clone())
            {
                Some(path) => TabKind::Editor(path),
                None => return,
            },
            CenterTab::Chat => match self.active_session().map(|session| session.id.clone()) {
                Some(id) if !id.is_empty() => TabKind::Session(id),
                _ => return,
            },
        };
        self.show_tab(tab);
    }

    /// Replace the primary strip with `tabs` (the split panes stay).
    pub fn replace_tabs(&mut self, tabs: TabModel) {
        let ids: Vec<String> = self.chats.sessions.iter().map(|s| s.id.clone()).collect();
        let dock = self.layout.bench.dock().clone();
        self.layout.bench = Workbench::restore(tabs, dock, self.layout.bench.area(), &ids);
    }
}

impl State {
    /// Save the way the desktop does (debounced, written on the writer thread).
    pub fn defer_saves(&mut self) {
        self.store.save_debounce = crate::persist::SAVE_DEBOUNCE;
    }

    /// Type into the composer.
    pub fn type_draft(&mut self, text: &str) {
        self.insert_draft(text);
    }

    /// Wait for the write in flight, then time what a due save costs the calling thread.
    pub fn time_deferred_save(&mut self) -> Duration {
        while self.save_worker_pending() {
            self.poll_save_worker();
            std::thread::yield_now();
        }
        let start = Instant::now();
        self.save_now();
        start.elapsed()
    }

    /// List `model` of `provider` as one that cannot be used (no key, not installed).
    pub fn add_unavailable_model(&mut self, provider: &str, model: &str) -> bool {
        if !self.add_fake_model(provider, model, |_, _| {}) {
            return false;
        }
        std::sync::Arc::get_mut(&mut self.models.providers).is_some_and(|registry| {
            registry.retain_models(|spec| spec.provider != provider || spec.id != model);
            registry.add_fake_model(
                lumen_provider::ModelSpec {
                    provider: provider.to_owned(),
                    provider_label: provider.to_owned(),
                    id: model.to_owned(),
                    label: model.to_owned(),
                    efforts: lumen_provider::Effort::ALL.to_vec(),
                    available: false,
                    note: String::new(),
                    agentic: false,
                },
                std::sync::Arc::new(
                    |_: &lumen_provider::ChatRequest,
                     _: &mut dyn FnMut(lumen_provider::ChatEvent)| {},
                ),
            );
            true
        })
    }

    /// Register an in-process fake provider for tests (no sockets or network).
    pub fn add_fake_model(
        &mut self,
        provider: &str,
        model: &str,
        responder: impl Fn(&lumen_provider::ChatRequest, &mut dyn FnMut(lumen_provider::ChatEvent))
        + Send
        + Sync
        + 'static,
    ) -> bool {
        let spec = lumen_provider::ModelSpec {
            provider: provider.to_owned(),
            provider_label: provider.to_owned(),
            id: model.to_owned(),
            label: model.to_owned(),
            efforts: lumen_provider::Effort::ALL.to_vec(),
            available: true,
            note: String::new(),
            agentic: false,
        };
        let Some(registry) = std::sync::Arc::get_mut(&mut self.models.providers) else {
            return false;
        };
        registry.add_fake_model(spec, std::sync::Arc::new(responder));
        true
    }
}
