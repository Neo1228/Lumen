//! The General pane's sub-pages: where new worktrees go (Workspace folder), which worktrees
//! other tools made show in the list (Worktrees from other tools) and the apps of the workspace
//! "Open in" menu. They live in `general.json` beside `preferences.json`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use lumen_workspace::open_in::{self, OpenInApp};
use lumen_workspace::placement::{self, Placement};
use lumen_workspace::worktree_sources::{self, AddOutcome, CustomSource, Visibility};
use serde::{Deserialize, Serialize};

use super::{SettingsField, SettingsUi};
use crate::State;
use crate::status::StatusMessage;

const FILE: &str = "general.json";
/// Larger than any real file; anything bigger is treated as damaged.
const MAX_BYTES: u64 = 256 * 1024;
/// Most per-workspace default apps remembered.
const MAX_WORKSPACE_DEFAULTS: usize = 200;

/// The sub-pages a General row opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsSub {
    WorkspaceFolder,
    Worktrees,
    OpenIn,
    EditorDiffs,
}

impl SettingsSub {
    pub const ALL: [Self; 4] = [
        Self::WorkspaceFolder,
        Self::Worktrees,
        Self::OpenIn,
        Self::EditorDiffs,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::WorkspaceFolder => "Workspace folder",
            Self::Worktrees => "Worktrees from other tools",
            Self::OpenIn => "Open in",
            Self::EditorDiffs => "Editor and diffs",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::WorkspaceFolder => "folder",
            Self::Worktrees => "worktrees",
            Self::OpenIn => "open-in",
            Self::EditorDiffs => "editor",
        }
    }

    /// The sub-page that owns the row `anchor` of the General pane, if any.
    #[must_use]
    pub fn owning(anchor: &str) -> Option<Self> {
        match anchor {
            "workdir" | "workspace-folder" | "workspace-nesting" => Some(Self::WorkspaceFolder),
            "worktree-sources" | "external-worktrees" => Some(Self::Worktrees),
            "open-in" | "open-in-apps" => Some(Self::OpenIn),
            "editor-link" | "editor-diffs" => Some(Self::EditorDiffs),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AppEntry {
    id: String,
    label: String,
    command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SourceEntry {
    id: String,
    root: String,
    #[serde(default)]
    shown: bool,
}

/// What `general.json` holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct GeneralFile {
    workspace_dir: String,
    nest_workspaces: bool,
    worktree_other_shown: bool,
    worktree_built_in_shown: Vec<String>,
    worktree_custom: Vec<SourceEntry>,
    open_in: Option<Vec<AppEntry>>,
    open_in_default: String,
    open_in_by_workspace: BTreeMap<String, String>,
}

impl Default for GeneralFile {
    fn default() -> Self {
        Self {
            workspace_dir: String::new(),
            nest_workspaces: true,
            worktree_other_shown: false,
            worktree_built_in_shown: Vec::new(),
            worktree_custom: Vec::new(),
            open_in: None,
            open_in_default: String::new(),
            open_in_by_workspace: BTreeMap::new(),
        }
    }
}

impl GeneralFile {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut file: Self = match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                lumen_core::fsutil::preserve_corrupt(&path);
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        file.workspace_dir = placement::normalize_dir(&file.workspace_dir).unwrap_or_default();
        let mut visibility = file.visibility();
        visibility.sanitize();
        file.set_visibility(&visibility);
        file
    }

    fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_atomic(&dir.join(FILE), text).map_err(|err| err.to_string())
    }

    /// Git settings once had a second worktree location. Its "app data" choice becomes the
    /// workspace folder, so both ways of creating a worktree use one place.
    pub(crate) fn adopt_worktree_location(
        &mut self,
        workflow: &mut super::workflow::WorkflowPrefs,
        dir: &Path,
    ) {
        if !workflow.worktrees_in_data_dir() {
            return;
        }
        "sibling".clone_into(&mut workflow.worktree_location);
        if self.workspace_dir.is_empty() {
            self.workspace_dir = dir.join("worktrees").to_string_lossy().into_owned();
            self.nest_workspaces = false;
            // Keep the old value on disk until the new one is there.
            if self.save(dir).is_err() {
                return;
            }
        }
        // A failed write is retried at the next start.
        let _ = workflow.save(dir);
    }

    fn visibility(&self) -> Visibility {
        Visibility {
            shown_built_in: self.worktree_built_in_shown.clone(),
            custom: self
                .worktree_custom
                .iter()
                .map(|source| CustomSource {
                    id: source.id.clone(),
                    root: source.root.clone(),
                    shown: source.shown,
                })
                .collect(),
            other_shown: self.worktree_other_shown,
        }
    }

    fn set_visibility(&mut self, visibility: &Visibility) {
        self.worktree_built_in_shown
            .clone_from(&visibility.shown_built_in);
        self.worktree_custom = visibility
            .custom
            .iter()
            .map(|source| SourceEntry {
                id: source.id.clone(),
                root: source.root.clone(),
                shown: source.shown,
            })
            .collect();
        self.worktree_other_shown = visibility.other_shown;
    }

    fn apps(&self) -> Vec<OpenInApp> {
        match &self.open_in {
            None => open_in::default_apps(),
            Some(entries) => entries
                .iter()
                .map(|entry| OpenInApp {
                    id: entry.id.clone(),
                    label: entry.label.clone(),
                    command: entry.command.clone(),
                })
                .collect(),
        }
    }

    fn set_apps(&mut self, apps: Vec<OpenInApp>) {
        self.open_in = Some(
            apps.into_iter()
                .map(|app| AppEntry {
                    id: app.id,
                    label: app.label,
                    command: app.command,
                })
                .collect(),
        );
    }
}

/// What the sub-pages remember while open (not saved).
#[derive(Debug, Default)]
pub(crate) struct GeneralPagesRuntime {
    /// Open in row whose label and command are being edited.
    pub(crate) editing_app: Option<String>,
    /// The "Add app" menu is open.
    pub(crate) add_menu: bool,
    /// Presets this computer has, probed once per visit.
    detected: RefCell<Option<Vec<&'static str>>>,
    /// Last problem a sub-page action hit.
    pub(crate) error: Option<String>,
    /// A native folder chooser that is open and the field its answer fills.
    picker: Option<(SettingsField, Receiver<Option<PathBuf>>)>,
}

/// The chooser command for this platform, or `None` when there is no native dialog to run.
pub(crate) fn folder_chooser() -> Option<Command> {
    lumen_platform::os_ui::folder_chooser_for(lumen_i18n::DesktopOs::current(), open_in::on_path)
}

pub(crate) fn run_folder_chooser(mut command: Command) -> Option<PathBuf> {
    let output = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let path = PathBuf::from(line.trim_end_matches('/'));
    path.is_absolute().then_some(path)
}

/// One row of the hidden-worktrees list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenWorktree {
    pub path: String,
    pub branch: String,
    pub source: String,
}

impl SettingsUi {
    /// The last problem a sub-page action hit.
    #[must_use]
    pub fn pages_error(&self) -> Option<&str> {
        self.general_pages.error.as_deref()
    }

    /// The Open in app whose label and command are being edited.
    #[must_use]
    pub fn editing_app(&self) -> Option<&str> {
        self.general_pages.editing_app.as_deref()
    }

    /// The "Add app" list is open.
    #[must_use]
    pub const fn open_in_menu_open(&self) -> bool {
        self.general_pages.add_menu
    }

    /// Id of a new custom app that is not saved yet.
    #[must_use]
    pub fn open_in_draft(&self) -> Option<&str> {
        self.custom_draft.as_deref()
    }
}

impl State {
    /// Whether the system has a native folder chooser to run.
    #[must_use]
    pub fn folder_chooser_available(&self) -> bool {
        folder_chooser().is_some()
    }

    /// Whether this computer has `app` (its bundle or its terminal command).
    #[must_use]
    pub fn open_in_available(&self, app: &OpenInApp) -> bool {
        match open_in::preset_of(app) {
            Some(preset) => {
                self.open_in_detected(preset.id) || {
                    let program = app.command.split_whitespace().next().unwrap_or("");
                    !program.is_empty() && open_in::on_path(program)
                }
            }
            None => {
                let program = app.command.split_whitespace().next().unwrap_or("");
                !program.is_empty() && open_in::on_path(program)
            }
        }
    }

    fn save_general(&mut self) {
        if let Err(err) = self.app.settings_ui.general_file.save(&self.host.data_dir) {
            self.status = StatusMessage::error(lumen_i18n::text_args(
                self.lang(),
                "state.prefs.save_failed",
                &[("err", lumen_i18n::Arg::Str(&err))],
            ));
        }
    }

    // Workspace folder

    /// Where new worktrees go.
    #[must_use]
    pub fn workspace_placement(&self) -> Placement {
        let file = &self.app.settings_ui.general_file;
        Placement {
            dir: file.workspace_dir.clone(),
            per_project: file.nest_workspaces,
        }
    }

    /// The workspace folder as typed (empty: next to the repository).
    #[must_use]
    pub fn workspace_dir(&self) -> &str {
        &self.app.settings_ui.general_file.workspace_dir
    }

    #[must_use]
    pub fn nest_workspaces(&self) -> bool {
        self.app.settings_ui.general_file.nest_workspaces
    }

    pub(crate) fn home_for_settings(&self) -> Option<PathBuf> {
        lumen_common::host::home_dir()
    }

    /// Save the workspace folder. Empty restores the default layout beside the repository.
    pub fn set_workspace_dir(&mut self, text: &str) {
        let Some(dir) = placement::normalize_dir(text) else {
            self.app.settings_ui.general_pages.error = Some(lumen_i18n::tr(
                "korean.msg.the_folder_has_characters_a_path_cannot",
            ));
            return;
        };
        self.app.settings_ui.general_pages.error = None;
        if dir == self.app.settings_ui.general_file.workspace_dir {
            return;
        }
        let candidate = Placement {
            dir: dir.clone(),
            per_project: true,
        };
        if let Some(base) = candidate.base(self.home_for_settings().as_deref())
            && base.is_absolute()
            && base.exists()
            && !base.is_dir()
        {
            self.app.settings_ui.general_pages.error = Some(lumen_i18n::tr(
                "korean.msg.that_path_is_a_file_not_a_folder",
            ));
            return;
        }
        self.app.settings_ui.general_file.workspace_dir = dir;
        self.save_general();
    }

    pub fn set_nest_workspaces(&mut self, on: bool) {
        self.app.settings_ui.general_file.nest_workspaces = on;
        self.save_general();
    }

    /// Fill the folder field from the saved value.
    pub(crate) fn prefill_workspace_dir(&mut self) {
        let dir = self.app.settings_ui.general_file.workspace_dir.clone();
        self.settings_set_text(SettingsField::WorkspaceDir, &dir);
    }

    pub(crate) fn commit_workspace_dir(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(SettingsField::WorkspaceDir)
            .to_owned();
        self.set_workspace_dir(&text);
        let saved = self.app.settings_ui.general_file.workspace_dir.clone();
        if self.app.settings_ui.general_pages.error.is_none() {
            self.settings_set_text(SettingsField::WorkspaceDir, &saved);
        }
    }

    /// Short summary shown on the General row.
    #[must_use]
    pub fn workspace_folder_summary(&self) -> (String, String) {
        let dir = self.workspace_dir();
        let value = if dir.is_empty() {
            "Next to the repository".to_owned()
        } else if self.nest_workspaces()
            && !self
                .workspace_placement()
                .is_relative(self.home_for_settings().as_deref())
        {
            "Folder per project".to_owned()
        } else {
            "One folder".to_owned()
        };
        let path = if dir.is_empty() {
            "<repo>-<name>".to_owned()
        } else {
            dir.to_owned()
        };
        (path, value)
    }

    // Worktrees from other tools

    /// Lumen's own worktree folder when it is a shared absolute one.
    pub(crate) fn managed_base(&self) -> Option<PathBuf> {
        self.workspace_placement()
            .base(self.home_for_settings().as_deref())
            .filter(|base| base.is_absolute())
    }

    #[must_use]
    pub fn worktree_visibility(&self) -> Visibility {
        self.app.settings_ui.general_file.visibility()
    }

    fn edit_visibility(&mut self, edit: impl FnOnce(&mut Visibility)) {
        let mut visibility = self.app.settings_ui.general_file.visibility();
        edit(&mut visibility);
        visibility.sanitize();
        self.app
            .settings_ui
            .general_file
            .set_visibility(&visibility);
        self.save_general();
        self.request_workspace_scan();
    }

    pub fn set_worktree_other_shown(&mut self, shown: bool) {
        self.edit_visibility(|visibility| visibility.other_shown = shown);
    }

    pub fn set_worktree_built_in_shown(&mut self, id: &str, shown: bool) {
        self.edit_visibility(|visibility| visibility.set_built_in(id, shown));
    }

    pub fn set_worktree_custom_shown(&mut self, id: &str, shown: bool) {
        self.edit_visibility(|visibility| visibility.set_custom(id, shown));
    }

    pub fn remove_worktree_source(&mut self, id: &str) {
        self.edit_visibility(|visibility| visibility.remove_custom(id));
    }

    /// Add the folder typed in the source field as a custom root (hidden until shown).
    pub fn add_worktree_source_from_field(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(SettingsField::WorktreeRoot)
            .to_owned();
        let expanded = expand_home(text.trim(), self.home_for_settings().as_deref());
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_nanos() & 0xFFFF_FFFF_FFFF).unwrap_or(0)
            });
        let mut visibility = self.app.settings_ui.general_file.visibility();
        let outcome = visibility.add_custom(&expanded, seed);
        if matches!(outcome, AddOutcome::Added(_)) {
            visibility.sanitize();
            self.app
                .settings_ui
                .general_file
                .set_visibility(&visibility);
            self.save_general();
            self.request_workspace_scan();
        }
        self.app.settings_ui.general_pages.error = match outcome {
            AddOutcome::Added(_) => {
                self.settings_set_text(SettingsField::WorktreeRoot, "");
                None
            }
            AddOutcome::Duplicate => {
                Some(lumen_i18n::tr("korean.msg.that_folder_is_already_listed"))
            }
            AddOutcome::Invalid => Some(lumen_i18n::tr("korean.msg.use_an_absolute_folder_path")),
            AddOutcome::Limit => Some(lumen_i18n::tr_with(
                "korean.msg.at_most_folders_can_be_added",
                &[("a1", &worktree_sources::MAX_CUSTOM_SOURCES)],
            )),
        };
    }

    /// Summary shown on the General row.
    #[must_use]
    pub fn worktree_sources_summary(&self) -> String {
        let visibility = self.worktree_visibility();
        let any_shown = !visibility.shown_built_in.is_empty()
            || visibility.custom.iter().any(|source| source.shown);
        if !visibility.custom.is_empty() || any_shown {
            "Custom rules".to_owned()
        } else if visibility.other_shown {
            "Shown by default".to_owned()
        } else {
            "All hidden".to_owned()
        }
    }

    /// Worktrees the sources hide right now, from the last scan (the hidden inbox).
    #[must_use]
    pub fn hidden_worktrees(&self) -> Vec<HiddenWorktree> {
        let visibility = self.worktree_visibility();
        let managed = self.managed_base();
        self.hidden_worktree_entries()
            .into_iter()
            .map(|(root, entry)| {
                let origin = visibility.origin(&root, &entry.path, managed.as_deref());
                HiddenWorktree {
                    path: entry.path.to_string_lossy().into_owned(),
                    branch: entry.branch.clone().unwrap_or_default(),
                    source: worktree_sources::origin_label(&visibility, &origin),
                }
            })
            .collect()
    }

    /// Show one hidden worktree by showing the source it belongs to.
    pub fn show_hidden_worktree_source(&mut self, path: &str) {
        let visibility = self.worktree_visibility();
        let managed = self.managed_base();
        let Some((root, entry_path)) = self
            .hidden_worktree_entries()
            .into_iter()
            .find(|(_, entry)| entry.path.to_string_lossy() == path)
            .map(|(root, entry)| (root, entry.path))
        else {
            return;
        };
        match visibility.origin(&root, &entry_path, managed.as_deref()) {
            worktree_sources::Origin::BuiltIn(id) => self.set_worktree_built_in_shown(id, true),
            worktree_sources::Origin::Custom(id) => self.set_worktree_custom_shown(&id, true),
            worktree_sources::Origin::Other => self.set_worktree_other_shown(true),
            worktree_sources::Origin::Managed => {}
        }
    }

    // Open in

    #[must_use]
    pub fn open_in_apps(&self) -> Vec<OpenInApp> {
        self.app.settings_ui.general_file.apps()
    }

    /// Presets this computer has (probed once per visit to the sub-page).
    #[must_use]
    pub fn open_in_detected(&self, id: &str) -> bool {
        let runtime = &self.app.settings_ui.general_pages;
        let mut cache = runtime.detected.borrow_mut();
        let detected = cache.get_or_insert_with(|| {
            open_in::detect(self.home_for_settings().as_deref())
                .into_iter()
                .map(|preset| preset.id)
                .collect()
        });
        detected.contains(&id)
    }

    fn commit_apps(&mut self, apps: Vec<OpenInApp>) {
        let apps = open_in::normalize(apps);
        let ids: Vec<&str> = apps.iter().map(|app| app.id.as_str()).collect();
        let file = &mut self.app.settings_ui.general_file;
        if !ids.contains(&file.open_in_default.as_str()) {
            file.open_in_default.clear();
        }
        file.open_in_by_workspace
            .retain(|_, id| ids.contains(&id.as_str()));
        file.set_apps(apps);
        self.save_general();
    }

    /// Add a preset to the menu.
    pub fn add_open_in_preset(&mut self, id: &str) {
        let Some(preset) = open_in::PRESETS.iter().find(|preset| preset.id == id) else {
            return;
        };
        let mut apps = self.open_in_apps();
        if apps.len() >= open_in::MAX_APPS || apps.iter().any(|app| app.id == id) {
            return;
        }
        apps.push(open_in::from_preset(preset));
        self.app.settings_ui.general_pages.add_menu = false;
        self.commit_apps(apps);
    }

    /// Add an empty custom app and open its editor.
    pub fn add_open_in_custom(&mut self) {
        let apps = self.open_in_apps();
        if apps.len() >= open_in::MAX_APPS {
            return;
        }
        let mut n = 1;
        let id = loop {
            let id = format!("custom{n}");
            if !apps.iter().any(|app| app.id == id) {
                break id;
            }
            n += 1;
        };
        self.app.settings_ui.general_pages.add_menu = false;
        self.app.settings_ui.general_pages.editing_app = Some(id.clone());
        self.app.settings_ui.general_pages.error = None;
        self.settings_set_text(SettingsField::OpenInLabel, "");
        self.settings_set_text(SettingsField::OpenInCommand, "");
        self.app.settings_ui.custom_draft = Some(id);
        self.settings_focus_field(SettingsField::OpenInLabel);
    }

    pub fn toggle_open_in_menu(&mut self) {
        let pages = &mut self.app.settings_ui.general_pages;
        pages.add_menu = !pages.add_menu;
    }

    /// Start editing the app `id`: fill the fields from it.
    pub fn edit_open_in(&mut self, id: &str) {
        if self.app.settings_ui.general_pages.editing_app.as_deref() == Some(id) {
            self.finish_open_in_edit();
            return;
        }
        let Some(app) = self.open_in_apps().into_iter().find(|app| app.id == id) else {
            return;
        };
        self.app.settings_ui.custom_draft = None;
        self.app.settings_ui.general_pages.editing_app = Some(id.to_owned());
        self.app.settings_ui.general_pages.error = None;
        self.settings_set_text(SettingsField::OpenInLabel, &app.label);
        self.settings_set_text(SettingsField::OpenInCommand, &app.command);
    }

    /// Save the edited app (or discard an incomplete new one) and close the editor.
    pub fn finish_open_in_edit(&mut self) {
        let Some(id) = self.app.settings_ui.general_pages.editing_app.clone() else {
            return;
        };
        let label = self
            .app
            .settings_ui
            .text(SettingsField::OpenInLabel)
            .trim()
            .to_owned();
        let command = self
            .app
            .settings_ui
            .text(SettingsField::OpenInCommand)
            .trim()
            .to_owned();
        let draft = self.app.settings_ui.custom_draft.as_deref() == Some(id.as_str());
        let mut apps = self.open_in_apps();
        let edited = OpenInApp {
            id: id.clone(),
            label,
            command,
        };
        if let Some(slot) = apps.iter_mut().find(|app| app.id == id) {
            if open_in::complete(&edited) {
                *slot = edited;
            }
        } else if draft && open_in::complete(&edited) && apps.len() < open_in::MAX_APPS {
            apps.push(edited);
        } else if draft {
            self.app.settings_ui.general_pages.error = Some(lumen_i18n::tr(
                "korean.msg.an_app_needs_a_menu_label_and_a_terminal",
            ));
        }
        self.app.settings_ui.general_pages.editing_app = None;
        self.app.settings_ui.custom_draft = None;
        self.settings_blur();
        self.commit_apps(apps);
    }

    pub fn remove_open_in(&mut self, id: &str) {
        let mut apps = self.open_in_apps();
        apps.retain(|app| app.id != id);
        if self.app.settings_ui.general_pages.editing_app.as_deref() == Some(id) {
            self.app.settings_ui.general_pages.editing_app = None;
            self.app.settings_ui.custom_draft = None;
        }
        self.commit_apps(apps);
    }

    /// Move the app `id` one place up (`delta < 0`) or down.
    pub fn move_open_in(&mut self, id: &str, delta: isize) {
        let mut apps = self.open_in_apps();
        let Some(at) = apps.iter().position(|app| app.id == id) else {
            return;
        };
        let Some(to) = at.checked_add_signed(delta).filter(|to| *to < apps.len()) else {
            return;
        };
        apps.swap(at, to);
        self.commit_apps(apps);
    }

    /// The app a workspace opens in by default: its own choice, else the global default, else
    /// the first app of the menu.
    #[must_use]
    pub fn open_in_default_for(&self, workspace: &str) -> Option<OpenInApp> {
        let apps = self.open_in_apps();
        let file = &self.app.settings_ui.general_file;
        let wanted = file
            .open_in_by_workspace
            .get(workspace)
            .map(String::as_str)
            .filter(|id| apps.iter().any(|app| app.id == *id))
            .or_else(|| {
                Some(file.open_in_default.as_str())
                    .filter(|id| apps.iter().any(|app| app.id == *id))
            });
        wanted
            .and_then(|id| apps.iter().find(|app| app.id == id).cloned())
            .or_else(|| apps.into_iter().next())
    }

    /// Make `id` the default app of every workspace without a choice of its own.
    pub fn set_open_in_default(&mut self, id: &str) {
        if self.open_in_apps().iter().any(|app| app.id == id) {
            self.app.settings_ui.general_file.open_in_default = id.to_owned();
            self.save_general();
        }
    }

    /// Make `id` the default app of `workspace`.
    pub fn set_open_in_for_workspace(&mut self, workspace: &str, id: &str) {
        if !self.open_in_apps().iter().any(|app| app.id == id) {
            return;
        }
        let map = &mut self.app.settings_ui.general_file.open_in_by_workspace;
        if map.len() >= MAX_WORKSPACE_DEFAULTS && !map.contains_key(workspace) {
            return;
        }
        map.insert(workspace.to_owned(), id.to_owned());
        self.save_general();
    }

    /// Open the workspace at `path` in the app `id`.
    pub fn open_workspace_in(&mut self, path: &str, id: &str) {
        let path = path.to_owned();
        let Some(app) = self.open_in_apps().into_iter().find(|app| app.id == id) else {
            return;
        };
        match open_in::launch(&app, Path::new(&path), self.home_for_settings().as_deref()) {
            Ok(()) => {
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "state.msg.opened_path_in_arg0",
                    &[
                        (
                            "path",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                        ),
                        (
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&app.label)),
                        ),
                    ],
                ));
            }
            Err(_) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.could_not_open_in_arg0",
                    &[(
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&app.label)),
                    )],
                ));
            }
        }
    }

    /// Open the native folder chooser; its answer fills `field` (the workspace folder is saved,
    /// a worktree source root is added).
    pub fn pick_settings_folder(&mut self, field: SettingsField) {
        self.pick_settings_path(field, folder_chooser());
    }

    /// Open the native file chooser; its answer fills `field` and applies it.
    pub fn pick_settings_file(&mut self, field: SettingsField) {
        let os = lumen_i18n::DesktopOs::current();
        self.pick_settings_path(
            field,
            lumen_platform::os_ui::file_chooser_for(os, open_in::on_path),
        );
    }

    fn pick_settings_path(&mut self, field: SettingsField, command: Option<Command>) {
        if self.app.settings_ui.general_pages.picker.is_some() {
            return;
        }
        let Some(command) = command else {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.attach_picker_unavailable"));
            return;
        };
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("lumen-folder-picker".to_owned())
            .spawn(lumen_i18n::inherit(move || {
                let _ = tx.send(run_folder_chooser(command));
            }));
        if spawned.is_ok() {
            self.app.settings_ui.general_pages.picker = Some((field, rx));
        }
    }

    /// Land a finished folder chooser; true when it changed visible state.
    pub(crate) fn land_folder_picker(&mut self) -> bool {
        let Some((field, rx)) = self.app.settings_ui.general_pages.picker.as_ref() else {
            return false;
        };
        let field = *field;
        let picked = match rx.try_recv() {
            Ok(picked) => picked,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => None,
        };
        self.app.settings_ui.general_pages.picker = None;
        if let Some(path) = picked {
            self.settings_path_picked(field, &path);
        }
        true
    }

    /// Fill `field` with a chosen path and do what its button would.
    pub(crate) fn settings_path_picked(&mut self, field: SettingsField, path: &Path) {
        let text = path.to_string_lossy().into_owned();
        self.settings_set_text(field, &text);
        match field {
            SettingsField::WorkspaceDir => self.commit_workspace_dir(),
            SettingsField::WorktreeRoot => self.add_worktree_source_from_field(),
            SettingsField::BotAvatarPath => self.bots_apply_avatar_field(),
            SettingsField::ColorSchemePath => {
                self.import_color_scheme(&text);
            }
            SettingsField::ProfileImportPath => self.preview_settings_import(),
            _ => {}
        }
    }

    /// Scenes: pretend this computer has every preset (the real probe depends on the machine).
    pub(crate) fn scene_detect_every_app(&mut self) {
        *self.app.settings_ui.general_pages.detected.borrow_mut() =
            Some(open_in::PRESETS.iter().map(|preset| preset.id).collect());
    }

    /// Reset what the sub-pages remember (called when one opens).
    pub(crate) fn enter_general_sub(&mut self, sub: SettingsSub) {
        self.app.settings_ui.general_pages.editing_app = None;
        self.app.settings_ui.general_pages.add_menu = false;
        self.app.settings_ui.general_pages.error = None;
        self.app.settings_ui.custom_draft = None;
        *self.app.settings_ui.general_pages.detected.borrow_mut() = None;
        match sub {
            SettingsSub::WorkspaceFolder => self.prefill_workspace_dir(),
            SettingsSub::Worktrees => {
                self.settings_set_text(SettingsField::WorktreeRoot, "");
                self.request_workspace_scan();
            }
            SettingsSub::OpenIn | SettingsSub::EditorDiffs => {}
        }
    }
}

/// `~` and `~/x` expanded against `home`.
#[must_use]
pub(super) fn expand_home(text: &str, home: Option<&Path>) -> String {
    if let Some(home) = home {
        if text == "~" {
            return home.to_string_lossy().into_owned();
        }
        if let Some(rest) = text.strip_prefix("~/") {
            return home.join(rest).to_string_lossy().into_owned();
        }
    }
    text.to_owned()
}
