//! Quick open: file indexing and the picker.

use super::ranker::Ask;
use super::*;

/// Deepest subfolder scanned from the workspace root for quick-open suggestions.
pub(super) const QUICK_SCAN_DEPTH: usize = 5;

/// Rows Quick Open lists.
const QUICK_ROWS: usize = 24;
/// Most sessions listed in the command palette session jump list.
/// Most files collected from a directory before sorting for quick-open suggestions.
pub(super) const QUICK_SCAN_RESULTS: usize = 50;

/// Quick Open index build; `refresh` rebuilds an index that is already in use.
pub(in super::super) struct QuickJob {
    pub(in super::super) job: Job<lumen_workspace::quick::QuickIndex>,
    pub(in super::super) root: PathBuf,
    pub(in super::super) refresh: bool,
}

fn quick_scan(root: &Path, dir: &Path, query: &str, depth: usize, out: &mut Vec<String>) {
    if depth > QUICK_SCAN_DEPTH || out.len() >= QUICK_SCAN_RESULTS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= QUICK_SCAN_RESULTS {
            break;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_ignored_entry(name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map(crate::util::relative_text)
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        if meta.is_dir() {
            if relative.to_lowercase().contains(query) {
                out.push(format!("{relative}/"));
            }
            quick_scan(root, &path, query, depth + 1, out);
        } else if meta.is_file() && relative.to_lowercase().contains(query) {
            out.push(relative);
        }
    }
}

impl State {
    pub(crate) fn start_quick_job(&mut self, root: &Path, refresh: bool) {
        if self
            .palette
            .quick_job
            .as_ref()
            .is_some_and(|job| job.root == root && job.refresh == refresh)
        {
            self.status = StatusMessage::indexing();
            return;
        }
        let worker_root = root.to_path_buf();
        let runner = self.palette.index_runner;
        self.status = StatusMessage::indexing();
        self.palette.quick_job = Some(QuickJob {
            job: Job::spawn(move || runner(&worker_root)),
            root: root.to_path_buf(),
            refresh,
        });
    }

    /// True while the Quick Open index is being built. Lets the picker show an indexing
    /// state instead of "no files" (the view is not wired to it yet).
    pub fn quick_indexing(&self) -> bool {
        self.palette.quick_job.is_some()
    }

    /// True when the workspace file index hit its primary path cap.
    pub fn quick_index_truncated(&self) -> bool {
        self.palette.quick_index.truncated
    }

    pub(in super::super) fn poll_quick_job(&mut self) -> bool {
        let mut symbol_changed = false;
        if let Some(pending) = self.palette.quick_symbol_job.as_ref() {
            let outcome = match pending.job.poll() {
                JobPoll::Pending => None,
                JobPoll::Done(result) => Some(result),
                JobPoll::Lost => Some(Err(lumen_workspace::quick::SymbolSearchError::Failed(
                    lumen_i18n::tr("korean.palette.symbol_search_failed"),
                ))),
            };
            if let Some(result) = outcome
                && let Some(done) = self.palette.quick_symbol_job.take()
            {
                let current_root = lumen_common::paths::canonicalize(&self.ws.cwd)
                    .unwrap_or_else(|_| self.ws.cwd.clone());
                if self.palette.picker == PickerKind::Quick
                    && self.quick_symbol_mode()
                    && done.root == current_root
                    && done.query == self.quick_symbol_query()
                {
                    match result {
                        Ok(hits) => {
                            self.palette.quick_symbols = hits;
                            self.palette.quick_symbol_error = None;
                        }
                        Err(err) => {
                            self.palette.quick_symbols.clear();
                            self.palette.quick_symbol_error = Some(err);
                        }
                    }
                    self.palette.quick_symbol_loading = false;
                    self.palette.picker_index = 0;
                    symbol_changed = true;
                }
            }
        }
        let Some(pending) = self.palette.quick_job.as_ref() else {
            return symbol_changed;
        };
        let index = match pending.job.poll() {
            JobPoll::Pending => return symbol_changed,
            JobPoll::Done(index) => Some(index),
            JobPoll::Lost => None,
        };
        let Some(done) = self.palette.quick_job.take() else {
            return false;
        };
        let current_root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let indexing = self.status.kind() == StatusKind::Indexing;
        if current_root != done.root {
            // The workspace changed while indexing: the result describes another tree.
            return true;
        }
        match index {
            Some(index) => {
                if indexing {
                    self.status = StatusMessage::ready();
                }
                self.palette.quick_index = std::sync::Arc::new(index);
                self.palette.quick_root = Some(done.root);
            }
            None => {
                self.palette.quick_root = Some(done.root);
                if indexing {
                    self.status = StatusMessage::error(lumen_i18n::tr("state.msg.indexing_failed"));
                }
            }
        }
        if self.palette.picker == PickerKind::Quick && !self.quick_symbol_mode() {
            self.refresh_picker_results();
        }
        true
    }

    pub(in super::super) fn open_quick_picker(&mut self) {
        self.open_quick_picker_query("");
    }

    pub(crate) fn open_quick_picker_query(&mut self, query: &str) {
        self.remember_picker_invoker();
        if self.page().is_some() || self.center_tab() != CenterTab::Chat {
            self.select_center_chat();
        }
        self.palette.picker = PickerKind::Quick;
        self.composer.fields.picker.set_preedit("");
        self.palette.picker_query = lumen_core::textutil::head(query.trim(), 80).to_owned();
        self.palette.picker_index = 0;
        self.chats.searching = false;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.layout.focused_seam = None;
        self.palette.quick_refresh_attempted = false;
        self.refresh_picker_results();
    }

    /// The folder of the workspace, resolved once per change of folder and not per keystroke.
    pub(crate) fn real_cwd(&self) -> PathBuf {
        let mut cache = self.palette.root_cache.borrow_mut();
        if cache.0 != self.ws.cwd || cache.1.as_os_str().is_empty() {
            let real = lumen_common::paths::canonicalize(&self.ws.cwd)
                .unwrap_or_else(|_| self.ws.cwd.clone());
            *cache = (self.ws.cwd.clone(), real);
        }
        cache.1.clone()
    }

    fn refresh_quick_results(&mut self) {
        let root = self.real_cwd();
        if self.palette.quick_root.as_deref() != Some(root.as_path()) {
            // Index this workspace off the UI thread; results arrive from `tick`.
            self.palette.quick_results.clear();
            self.palette.picker_index = 0;
            self.palette.quick_refresh_attempted = false;
            self.start_quick_job(&root, false);
            return;
        }
        let query = lumen_workspace::quick::parse_location(&self.palette.picker_query).query;
        let ranked = self.palette.quick_rank.rows(Ask {
            root: &root,
            index: &self.palette.quick_index,
            query: &query,
            recent: &self.ws.recent_files,
            limit: QUICK_ROWS,
        });
        if !ranked.current {
            // The last rows stay until the new ones are in.
            if !ranked.rows.is_empty() {
                self.palette.quick_results = ranked.rows;
            }
            return;
        }
        if ranked.rows.is_empty()
            && !query.trim().is_empty()
            && !self.palette.quick_refresh_attempted
        {
            // Files may have appeared since the index was built: rebuild once.
            self.palette.quick_refresh_attempted = true;
            self.start_quick_job(&root, true);
        }
        self.palette.quick_results = ranked.rows;
        if self.palette.picker_index >= self.palette.quick_results.len() {
            self.palette.picker_index = self.palette.quick_results.len().saturating_sub(1);
        }
    }

    /// Take rows the ranking jobs finished. True when a surface has to repaint.
    pub(crate) fn poll_ranking(&mut self) -> bool {
        let quick = self.palette.quick_rank.poll();
        if quick && self.palette.picker == PickerKind::Quick && !self.quick_symbol_mode() {
            self.refresh_picker_results();
        }
        let mention = self.palette.mention_rank.poll();
        let omnibox = self.palette.omnibox_rank.poll();
        quick || mention || omnibox
    }

    /// Enter on the picker. Rows of an earlier query are never run.
    pub(crate) fn picker_confirm(&mut self) {
        if self.palette.picker == PickerKind::Quick
            && !self.quick_symbol_mode()
            && self.palette.quick_rank.outdated()
        {
            return;
        }
        self.picker_activate();
    }

    pub(in super::super) fn refresh_picker_results(&mut self) {
        match self.palette.picker {
            PickerKind::Quick if self.quick_symbol_mode() => {
                let need = self.quick_symbol_query();
                if need.is_empty() {
                    self.palette.quick_symbol_job = None;
                    self.palette.quick_symbol_loading = false;
                    self.palette.quick_symbol_error = None;
                    self.palette.quick_symbols.clear();
                    self.palette.picker_index = 0;
                    return;
                }
                let root = lumen_common::paths::canonicalize(&self.ws.cwd)
                    .unwrap_or_else(|_| self.ws.cwd.clone());
                let current = self
                    .palette
                    .quick_symbol_job
                    .as_ref()
                    .is_some_and(|job| job.root == root && job.query == need);
                if !current {
                    self.start_quick_symbol_job(&root, &need);
                }
                self.palette.picker_index = 0;
            }
            PickerKind::Quick => self.refresh_quick_results(),
            PickerKind::Jump => {
                let query = self.palette.picker_query.clone();
                self.palette.jump_results = self.build_jump_entries(&query);
                if self.palette.picker_index >= self.palette.jump_results.len() {
                    self.palette.picker_index = self.palette.jump_results.len().saturating_sub(1);
                }
            }
            _ => {}
        }
    }

    pub fn set_picker(&mut self, picker: PickerKind) {
        if picker == PickerKind::Quick {
            self.open_quick_picker();
            return;
        }
        if picker == PickerKind::Jump {
            self.open_jump_picker();
            return;
        }
        // A remote chat chooses among its host's models.
        if picker == PickerKind::Models && self.remote_open_model_picker() {
            return;
        }
        self.composer.fields.picker.set_preedit("");
        if self.palette.picker == picker {
            self.palette.close();
        } else {
            self.remember_picker_invoker();
            if picker == PickerKind::Models {
                // The rows offer "Sign in" for a CLI without a login.
                self.connections_probe();
                let provider = self.models.provider.clone();
                self.list_agent_options(&provider);
            }
            self.palette.picker = picker;
            self.palette.picker_query.clear();
            self.transcript.chat_extras.provider_filter = None;
            self.palette.picker_index = self.current_value_index(picker);
            if picker != PickerKind::None {
                // The worker sheet covers the chat column (and the picker with it): close it.
                if self.fleet.worker_sheet.is_some() {
                    self.close_worker_sheet();
                }
                if self.page().is_some() || self.center_tab() != CenterTab::Chat {
                    self.select_center_chat();
                }
                self.chats.searching = false;
                self.set_focus(FocusArea::Chat);
                self.set_focused_group(PRIMARY_GROUP);
                self.layout.focused_seam = None;
            }
        }
    }

    pub fn picker_count(&self) -> usize {
        match self.palette.picker {
            PickerKind::Models => self.filtered_models().len(),
            PickerKind::Modes => 3,
            PickerKind::Efforts => self
                .selected_model()
                .map(|m| m.efforts.len())
                .unwrap_or(Effort::ALL.len()),
            PickerKind::Commands => self.filtered_palette_commands().len(),
            PickerKind::Quick if self.quick_symbol_mode() => self.palette.quick_symbols.len(),
            PickerKind::Quick => self.palette.quick_results.len(),
            PickerKind::Jump => self.palette.jump_results.len(),
            PickerKind::Context => self.context_panel_rows().len(),
            PickerKind::None => 0,
        }
    }

    /// Click on picker row `index`: highlight it and run it.
    pub fn picker_pick(&mut self, index: usize) {
        self.palette.picker_index = index;
        self.picker_activate();
    }

    pub(crate) fn picker_activate(&mut self) {
        let index = self.palette.picker_index;
        let kind = self.palette.picker;
        match kind {
            PickerKind::Models => {
                if let Some(model) = self.filtered_models().get(index).cloned() {
                    if !model.available && self.provider_fix(&model.provider).is_none() {
                        // Without a step of its own it cannot be picked: Enter opens the same
                        // account setup as its Connect button.
                        self.apply_provider_fix(
                            &model.provider,
                            crate::connections::ProviderFix::AddKey,
                        );
                    } else {
                        self.select_model(&model.provider, &model.id);
                        // A model that cannot answer takes the person to what it needs.
                        if !model.available {
                            self.run_provider_fix(&model.provider);
                        }
                    }
                }
            }
            PickerKind::Modes => {
                let mode = match index {
                    0 => HarnessMode::Plan,
                    1 => HarnessMode::Build,
                    2 => HarnessMode::AcceptEdits,
                    _ => HarnessMode::Full,
                };
                self.select_mode(mode);
            }
            PickerKind::Efforts => {
                let efforts = self
                    .selected_model()
                    .map(|m| m.efforts.clone())
                    .unwrap_or_else(|| Effort::ALL.to_vec());
                if let Some(effort) = efforts.get(index).copied() {
                    self.select_effort(effort);
                }
            }
            PickerKind::Commands => {
                let commands = self.filtered_palette_commands();
                if let Some(command) = commands.get(index).copied() {
                    // A command that opens another picker (Models, Quick Open) returns to the
                    // same invoker as the palette.
                    let invoker = self.frame.menu.picker_return.take();
                    self.execute_palette_command(command.id);
                    if self.palette.picker != PickerKind::None && invoker.is_some() {
                        self.frame.menu.picker_return = invoker;
                    }
                }
            }
            PickerKind::Quick => {
                if self.quick_symbol_mode() {
                    if let Some(hit) = self.palette.quick_symbols.get(index).cloned() {
                        let target = format!("{}:{}", hit.path, hit.line);
                        self.palette.close();
                        self.open_file(&target);
                    }
                } else if let Some(path) = self.palette.quick_results.get(index).cloned() {
                    let location =
                        lumen_workspace::quick::parse_location(&self.palette.picker_query);
                    let target = match (location.line, location.column) {
                        (Some(line), Some(column)) => format!("{path}:{line}:{column}"),
                        (Some(line), None) => format!("{path}:{line}"),
                        (None, _) => path,
                    };
                    self.palette.close();
                    self.open_file(&target);
                }
            }
            PickerKind::Context => {
                self.palette.close();
            }
            PickerKind::Jump => {
                if let Some(entry) = self.palette.jump_results.get(index).cloned() {
                    self.palette.close();
                    self.activate_jump_target(entry.target);
                }
            }
            PickerKind::None => {}
        }
        // Choice and context pickers change state in place: give focus back to the surface that
        // opened them instead of leaving it on the chat column. Quick/Jump hand focus to the
        // opened file and consume the snapshot so no later close restores stale focus.
        match kind {
            PickerKind::Models | PickerKind::Modes | PickerKind::Efforts | PickerKind::Context => {
                if let Some(snapshot) = self.frame.menu.picker_return.take() {
                    self.restore_focus(snapshot);
                }
            }
            PickerKind::Quick | PickerKind::Jump => {
                self.frame.menu.picker_return = None;
            }
            PickerKind::Commands | PickerKind::None => {}
        }
    }

    pub(in super::super) fn handle_quick_open(&mut self, rest: &str) {
        let raw = rest.trim();
        if raw.is_empty() {
            self.open_quick_picker();
            return;
        }
        let query = raw.to_lowercase();
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let mut matches = Vec::new();
        quick_scan(&root, &root, &query, 0, &mut matches);
        if matches.is_empty() {
            self.push_system(lumen_i18n::tr_args(
                "korean.palette.no_files_matching",
                &[(
                    "rest",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&rest)),
                )],
            ));
        } else {
            matches.truncate(25);
            self.push_system(lumen_i18n::tr_args(
                "korean.palette.matches_n",
                &[("list", lumen_i18n::Arg::Str(&matches.join("\n")))],
            ));
        }
    }
}
