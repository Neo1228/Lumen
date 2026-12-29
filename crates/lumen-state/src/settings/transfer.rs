//! Moving a setup: the settings backup file, the VS Code import and the list of what Lumen has
//! created on this computer.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use super::{GeneralFile, Prefs, SettingsField, SettingsUi};
use crate::State;
use crate::data_removal::{self, Inventory};
use crate::profile_backup::{self, AppFlags, ApplyError, ImportPlan, ProfileError};
use crate::status::StatusMessage;
use lumen_editor::editor_import::{self, EditorPlan, EditorSource, Locations, Setting};
use lumen_i18n::{Arg, display_arg, tr, tr_args};

/// Previews and lists the settings panes keep between frames.
#[derive(Debug, Default)]
pub(crate) struct Transfer {
    profile: Option<ImportPlan>,
    editor: Option<EditorPlan>,
    /// Looked up the first time the editor pane asks.
    editors: OnceCell<Vec<EditorSource>>,
    removal: Option<Inventory>,
    listing: bool,
}

/// One line of a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewLine {
    pub name: String,
    pub value: String,
}

/// What the VS Code import would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorPreview {
    pub editor: &'static str,
    pub changes: Vec<PreviewLine>,
    pub unmapped: Vec<String>,
}

fn on_off(on: bool) -> String {
    tr(if on {
        "platform_cli.transfer.on"
    } else {
        "platform_cli.transfer.off"
    })
}

fn value_text(setting: &Setting) -> String {
    match setting {
        Setting::FontSize(n) | Setting::TerminalFontSize(n) | Setting::LineHeight(n) => {
            n.to_string()
        }
        Setting::FontFamily(family) => family.label().to_owned(),
        Setting::FontWeight(n) => n.to_string(),
        Setting::Ligatures(mode) => tr(mode.label()),
        Setting::IndentWidth(n) => n.to_string(),
        Setting::AutoSaveDelay(ms) => format!("{ms} ms"),
        Setting::EndOfLine(mode) => mode.id().to_ascii_uppercase(),
        Setting::ThemeDark(dark) => tr(if *dark {
            "platform_cli.transfer.dark"
        } else {
            "platform_cli.transfer.light"
        }),
        Setting::FollowSystemTheme => tr("platform_cli.transfer.system"),
        Setting::VimMode => tr("settings.vim"),
        Setting::Shortcut { chord, .. } => chord.clone(),
        Setting::WordWrap(on)
        | Setting::Minimap(on)
        | Setting::FormatOnSave(on)
        | Setting::AutoSave(on)
        | Setting::FinalNewline(on)
        | Setting::TrimTrailing(on) => on_off(*on),
    }
}

/// Where an export goes: Downloads, so it is easy to carry to another computer.
fn export_dir(data_dir: &Path, headless: bool) -> PathBuf {
    lumen_common::host::home_dir()
        .filter(|_| !headless)
        .map(|home| home.join("Downloads"))
        .filter(|dir| dir.is_dir())
        .unwrap_or_else(|| data_dir.to_path_buf())
}

impl State {
    fn app_flags(&self) -> AppFlags {
        AppFlags {
            theme_dark: self.app.theme_dark,
            vim_mode: self.code.vim_mode,
            format_on_save: self.code.format_on_save,
        }
    }

    fn transfer(&self) -> &Transfer {
        &self.app.settings_ui.transfer
    }

    /// Write the backup file and copy its path.
    pub fn export_settings_profile(&mut self) {
        let dir = export_dir(&self.host.data_dir, self.host.headless);
        let path = dir.join("lumen-settings.json");
        let (text, omitted) = profile_backup::export(&self.host.data_dir, self.app_flags());
        match lumen_core::fsutil::write_private(&path, text) {
            Ok(()) => {
                let shown = path.display().to_string();
                self.copy_text(&shown, "settings file path");
                self.status = StatusMessage::success(tr_args(
                    "platform_cli.backup.exported",
                    &[
                        ("path", Arg::Str(&self.tilde_path(&shown))),
                        ("n", Arg::Usize(omitted)),
                    ],
                ));
            }
            Err(err) => self.transfer_failed("platform_cli.backup.export_failed", &err.to_string()),
        }
    }

    fn transfer_failed(&mut self, id: &str, why: &str) {
        self.status = StatusMessage::error(tr_args(id, &[("why", Arg::Str(&display_arg(&why)))]));
    }

    /// Read the file named in the import field and show what it would change.
    pub fn preview_settings_import(&mut self) {
        let text = self
            .app
            .settings_ui
            .text(SettingsField::ProfileImportPath)
            .trim()
            .to_owned();
        self.app.settings_ui.transfer.profile = None;
        if text.is_empty() {
            self.status = StatusMessage::info(tr("platform_cli.backup.choose_first"));
            return;
        }
        let path = match (text.strip_prefix("~/"), lumen_common::host::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(&text),
        };
        match profile_backup::plan(&self.host.data_dir, &path, self.app_flags()) {
            Ok(plan) if plan.is_empty() && plan.missing_plugins.is_empty() => {
                self.status = StatusMessage::info(tr("platform_cli.backup.nothing"));
            }
            Ok(plan) => self.app.settings_ui.transfer.profile = Some(plan),
            Err(ProfileError::NotProfile) => {
                self.status = StatusMessage::error(tr("platform_cli.backup.not_profile"));
            }
            Err(ProfileError::Newer(_)) => {
                self.status = StatusMessage::error(tr("platform_cli.backup.newer"));
            }
            Err(ProfileError::Read(why)) => {
                self.transfer_failed("platform_cli.backup.import_failed", &why);
            }
        }
    }

    /// The pending settings import, if one is previewed.
    #[must_use]
    pub fn settings_import(&self) -> Option<&ImportPlan> {
        self.transfer().profile.as_ref()
    }

    pub fn cancel_settings_import(&mut self) {
        self.app.settings_ui.transfer.profile = None;
    }

    /// Write the previewed import and reload what it replaced.
    pub fn apply_settings_import(&mut self) {
        let Some(plan) = self.app.settings_ui.transfer.profile.take() else {
            return;
        };
        match profile_backup::apply(&self.host.data_dir, &plan, self.app_flags()) {
            Ok(_) => self.reload_settings_files(),
            Err(ApplyError::Changed) => {
                self.status = StatusMessage::info(tr("platform_cli.backup.changed"));
                return;
            }
            Err(ApplyError::Write(why)) => {
                // Files written before the failure count too.
                self.reload_settings_files();
                self.transfer_failed("platform_cli.backup.import_failed", &why);
                return;
            }
        }
        if let Some(flags) = plan.app {
            if flags.theme_dark != self.app.theme_dark {
                self.set_theme(flags.theme_dark);
            }
            self.set_vim_mode(flags.vim_mode);
            self.set_format_on_save(flags.format_on_save);
        }
        self.status = StatusMessage::success(tr("platform_cli.backup.imported"));
    }

    fn reload_settings_files(&mut self) {
        let dir = self.host.data_dir.clone();
        let ui: &mut SettingsUi = &mut self.app.settings_ui;
        ui.prefs = Prefs::load(&dir);
        ui.workflow = SettingsUi::load_workflow(&dir);
        ui.themes = super::themes::ThemesUi::load(&dir);
        ui.general_file = GeneralFile::load(&dir);
        self.fleet.agent_launch.prefs = crate::pane_prefs::PanePrefs::load(&dir);
        self.sync_agent_tools();
        self.reload_catalog();
        self.app.keys.map = lumen_keymap::Keymap::load(&dir);
        lumen_i18n::set_current(self.lang());
        // Providers come from provider.json and acp_agents.json.
        self.accounts_reload();
        self.rebuild_registry_rows();
        self.accounts_rediscover();
    }

    /// Editors on this computer that have settings to import.
    #[must_use]
    pub fn importable_editors(&self) -> &[EditorSource] {
        self.transfer().editors.get_or_init(|| {
            // Snapshots and headless runs must not depend on the machine.
            if self.host.headless || self.host.scene_fixed {
                return Vec::new();
            }
            Locations::current()
                .map(|at| editor_import::detect(&at))
                .unwrap_or_default()
        })
    }

    pub fn preview_editor_import(&mut self, index: usize) {
        let Some(source) = self.importable_editors().get(index).cloned() else {
            return;
        };
        match editor_import::plan(&source) {
            Ok(plan) => self.app.settings_ui.transfer.editor = Some(plan),
            Err(why) => self.transfer_failed("platform_cli.editor_import.failed", &why),
        }
    }

    #[must_use]
    pub fn editor_preview(&self) -> Option<EditorPreview> {
        let plan = self.transfer().editor.as_ref()?;
        let changes = plan
            .settings
            .iter()
            .map(|setting| PreviewLine {
                name: match setting {
                    Setting::Shortcut { action, .. } => lumen_keymap::table::action(action)
                        .map_or_else(|| (*action).to_owned(), |def| tr(def.title)),
                    _ => setting.label_id().map(tr).unwrap_or_default(),
                },
                value: value_text(setting),
            })
            .collect();
        Some(EditorPreview {
            editor: plan.editor,
            changes,
            unmapped: plan.unmapped.clone(),
        })
    }

    pub fn cancel_editor_import(&mut self) {
        self.app.settings_ui.transfer.editor = None;
    }

    pub fn apply_editor_import(&mut self) {
        let Some(plan) = self.app.settings_ui.transfer.editor.take() else {
            return;
        };
        let mut shortcuts = Vec::new();
        for setting in plan.settings {
            match setting {
                Setting::FontSize(n) => self.set_editor_font_size(n),
                Setting::FontFamily(family) => self.set_editor_font_family(family),
                Setting::FontWeight(n) => self.set_editor_font_weight(n),
                Setting::LineHeight(n) => self.set_editor_line_height(n),
                Setting::Ligatures(mode) => self.set_editor_ligatures(mode),
                Setting::TerminalFontSize(n) => self.set_terminal_font_size(n),
                Setting::IndentWidth(n) => self.set_indent_width(n),
                Setting::WordWrap(on) => self.set_word_wrap(on),
                Setting::Minimap(on) => self.set_editor_minimap(on),
                Setting::FormatOnSave(on) => self.set_format_on_save(on),
                Setting::AutoSave(on) => self.set_auto_save(on),
                Setting::AutoSaveDelay(ms) => self.set_auto_save_delay_ms(ms),
                Setting::FinalNewline(on) => self.set_final_newline(on),
                Setting::TrimTrailing(on) => self.set_trim_trailing_whitespace(on),
                Setting::EndOfLine(mode) => self.set_editor_end_of_line(mode),
                Setting::ThemeDark(dark) => self.set_theme(dark),
                Setting::FollowSystemTheme => self.set_theme_follow_system(true),
                Setting::VimMode => self.set_vim_mode(true),
                Setting::Shortcut { action, chord } => shortcuts.push((action, chord)),
            }
        }
        if !shortcuts.is_empty()
            && let Err(why) = self.add_shortcuts(&shortcuts)
        {
            self.transfer_failed("platform_cli.editor_import.failed", &why);
            return;
        }
        self.status = StatusMessage::success(tr_args(
            "platform_cli.editor_import.done",
            &[("editor", Arg::Str(plan.editor))],
        ));
    }

    /// Add bindings to `keybindings.json`, keeping the other ones.
    fn add_shortcuts(&mut self, shortcuts: &[(&str, String)]) -> Result<(), String> {
        let path = self.host.data_dir.join(lumen_keymap::KEYBINDINGS_FILE);
        let mut document: serde_json::Value = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
            Err(e) => return Err(e.to_string()),
        };
        let Some(root) = document.as_object_mut() else {
            return Err("keybindings.json is not an object".to_owned());
        };
        let bindings = root
            .entry("bindings")
            .or_insert_with(|| serde_json::json!({}));
        let Some(bindings) = bindings.as_object_mut() else {
            return Err("keybindings.json: bindings is not an object".to_owned());
        };
        // Several imported chords of one action replace its list together.
        let mut grouped = std::collections::BTreeMap::<&str, Vec<&str>>::new();
        for (action, chord) in shortcuts {
            grouped.entry(action).or_default().push(chord);
        }
        for (action, chords) in grouped {
            bindings.insert(action.to_owned(), serde_json::json!(chords));
        }
        let text = serde_json::to_string_pretty(&document).map_err(|e| e.to_string())?;
        lumen_core::fsutil::write_private(&path, text).map_err(|e| e.to_string())?;
        self.app.keys.map = lumen_keymap::Keymap::load(&self.host.data_dir);
        Ok(())
    }

    /// The list of what Lumen created, once asked for.
    #[must_use]
    pub fn removal_inventory(&self) -> Option<&Inventory> {
        self.transfer().removal.as_ref()
    }

    /// The list is being gathered.
    #[must_use]
    pub fn removal_listing(&self) -> bool {
        self.transfer().listing
    }

    /// Show or hide the removal list. Gathering it walks the data folder, so it runs as a task.
    pub fn toggle_removal_inventory(&mut self) {
        let transfer = &mut self.app.settings_ui.transfer;
        if transfer.removal.take().is_some() || transfer.listing {
            return;
        }
        transfer.listing = true;
        let dir = self.host.data_dir.clone();
        let home = lumen_common::host::home_dir().filter(|_| !self.host.headless);
        self.spawn_task(
            tr("korean.msg.measuring_data"),
            move || {
                let secrets = lumen_common::secrets::SecretStore::open(&dir);
                data_removal::inventory(&dir, home.as_deref().unwrap_or(&dir), &secrets)
            },
            |state, found| {
                let transfer = &mut state.app.settings_ui.transfer;
                transfer.listing = false;
                transfer.removal = Some(found);
            },
        );
    }

    /// Copy the command that removes it, to run after quitting.
    pub fn copy_uninstall_command(&mut self) {
        let exe = std::env::current_exe()
            .map_or_else(|_| "lumen".to_owned(), |path| path.display().to_string());
        self.copy_text(&format!("\"{exe}\" uninstall --yes"), "uninstall command");
    }
}

/// Scenes: fixed previews, so a snapshot never reads this computer.
impl State {
    pub(crate) fn scene_settings_import(&mut self) {
        self.show_settings_pane(super::SettingsPane::General);
        self.status = StatusMessage::ready();
        let change = |file: &str, setting: &str, before: Option<&str>, after: &str| {
            profile_backup::ProfileChange {
                file: file.to_owned(),
                setting: setting.to_owned(),
                before: before.map(str::to_owned),
                after: after.to_owned(),
            }
        };
        self.app.settings_ui.transfer.profile = Some(ImportPlan::preview_only(
            vec![
                change(
                    "approval-rules.json",
                    "/work/app",
                    None,
                    r#"["cargo test"]"#,
                ),
                change("mcp.json", "mcpServers.files.command", None, "files-server"),
                change("preferences.json", "editor_font_size", Some("13.0"), "15.0"),
                change(
                    "keybindings.json",
                    "bindings.editor.save",
                    None,
                    r#"["Mod+S"]"#,
                ),
            ],
            vec![profile_backup::PluginRef {
                id: "review-tools".to_owned(),
                source: "https://git.internal/review-tools".to_owned(),
                version: "1.2.0".to_owned(),
            }],
        ));
        self.settings_reveal("settings-import");
    }

    pub(crate) fn scene_editor_import(&mut self) {
        self.show_settings_pane(super::SettingsPane::General);
        self.settings_open_sub(super::SettingsSub::EditorDiffs);
        self.status = StatusMessage::ready();
        self.app.settings_ui.transfer.editors =
            OnceCell::from(vec![EditorSource::named("VS Code")]);
        self.app.settings_ui.transfer.editor = Some(EditorPlan {
            editor: "VS Code",
            settings: vec![
                Setting::FontSize(15.0),
                Setting::FontFamily(super::TerminalFontFamily::FiraCode),
                Setting::WordWrap(true),
                Setting::FormatOnSave(true),
                Setting::ThemeDark(false),
                Setting::VimMode,
                Setting::Shortcut {
                    action: "palette.quickOpen",
                    chord: "Mod+Shift+O".to_owned(),
                },
            ],
            unmapped: vec![
                "editor.rulers".to_owned(),
                "editor.renderWhitespace".to_owned(),
            ],
        });
    }

    pub(crate) fn scene_remove_data(&mut self) {
        self.scene_settings_privacy();
        self.status = StatusMessage::ready();
        let entry = |category, name: &str| data_removal::Entry {
            category,
            name: name.to_owned(),
            bytes: 0,
        };
        use data_removal::Category::{Data, Hook, Kept, Secret};
        self.app.settings_ui.transfer.removal = Some(Inventory {
            data_dir: PathBuf::from("/data/lumen"),
            entries: vec![
                entry(Hook, "claude: /home/me/.claude/settings.json"),
                entry(Hook, "codex: /home/me/.codex/config.toml"),
                entry(Secret, "provider.openai"),
                entry(Data, "/data/lumen/preferences.json"),
                entry(Data, "/data/lumen/sessions.json"),
                entry(Kept, "/data/lumen/worktrees"),
            ],
            unrecognised_data_dir: false,
        });
        self.settings_reveal("remove-data");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> (lumen_common::testutil::TestDir, State) {
        let root = lumen_common::testutil::TestDir::with_prefix("lumen-transfer", name);
        let state = State::headless_with_data_dir(root.join("data"));
        (root, state)
    }

    #[test]
    fn import_of_a_backup_takes_effect_without_a_restart() {
        let (root, mut from) = state("from");
        from.set_editor_font_size(17.0);
        from.export_settings_profile();
        let file = root.join("data/lumen-settings.json");
        let (_other, mut to) = state("to");
        let path = file.display().to_string();
        to.settings_set_text(SettingsField::ProfileImportPath, &path);
        to.preview_settings_import();
        assert!(to.settings_import().is_some(), "{}", to.status.text());
        to.apply_settings_import();
        assert!((to.settings_ui().prefs().editor_font_size() - 17.0).abs() < f32::EPSILON);
    }

    #[test]
    fn import_from_an_editor_applies_settings_and_shortcuts() {
        let (root, mut state) = state("editor");
        let user = root.join("config/Code/User");
        std::fs::create_dir_all(&user).expect("dir");
        std::fs::write(user.join("settings.json"), r#"{"editor.fontSize": 18}"#).expect("write");
        std::fs::write(
            user.join("keybindings.json"),
            r#"[{"key":"alt+shift+down","command":"workbench.action.files.save"}]"#,
        )
        .expect("write");
        let at = Locations {
            home: root.join("home"),
            config: root.join("config"),
        };
        state.app.settings_ui.transfer.editors = OnceCell::from(editor_import::detect(&at));
        state.preview_editor_import(0);
        assert_eq!(state.editor_preview().map(|p| p.changes.len()), Some(2));
        state.apply_editor_import();
        assert!((state.settings_ui().prefs().editor_font_size() - 18.0).abs() < f32::EPSILON);
        let saved = std::fs::read_to_string(state.host.data_dir.join("keybindings.json"))
            .unwrap_or_default();
        assert!(saved.contains("editor.save"), "{saved}");
    }

    fn import_into(to: &mut State, from: &mut State, file: &Path) {
        from.export_settings_profile();
        to.settings_set_text(
            SettingsField::ProfileImportPath,
            &file.display().to_string(),
        );
        to.preview_settings_import();
        to.apply_settings_import();
    }

    #[test]
    fn import_applies_providers_and_agent_settings_without_a_restart() {
        let (root, mut from) = state("apply-from");
        std::fs::write(
            from.host.data_dir.join("provider.json"),
            r#"{"openai":{"models":[{"id":"imported-model","name":"Imported"}]}}"#,
        )
        .expect("provider");
        std::fs::write(
            from.host.data_dir.join("agent_catalog.json"),
            r#"{"agents":{"claude":{"command":"imported-claude"}}}"#,
        )
        .expect("catalog");
        let (_other, mut to) = state("apply-to");
        std::fs::write(
            to.host.data_dir.join("provider.json"),
            r#"{"openai":{"api_key":"test-key"}}"#,
        )
        .expect("local provider");
        // Provider config is read from the process data folder, which is the app's in a real run.
        lumen_provider::use_data_dir_for_tests(&to.host.data_dir);
        to.accounts_rediscover();
        let has_model = |state: &State| {
            state
                .models
                .providers
                .models()
                .iter()
                .any(|model| model.id == "imported-model")
        };
        assert!(!has_model(&to));
        import_into(&mut to, &mut from, &root.join("data/lumen-settings.json"));
        assert!(has_model(&to), "{}", to.status.text());
        assert_eq!(
            to.agent_cli("claude").map(|cli| cli.command.clone()),
            Some("imported-claude".to_owned())
        );
    }

    #[test]
    fn import_aborts_when_settings_changed_after_the_preview() {
        let (root, mut from) = state("changed-from");
        from.set_editor_font_size(17.0);
        from.export_settings_profile();
        let (_other, mut to) = state("changed-to");
        let file = root.join("data/lumen-settings.json");
        to.settings_set_text(
            SettingsField::ProfileImportPath,
            &file.display().to_string(),
        );
        to.preview_settings_import();
        to.set_editor_font_size(19.0);
        to.apply_settings_import();
        assert!((to.settings_ui().prefs().editor_font_size() - 19.0).abs() < f32::EPSILON);
    }

    #[test]
    fn uninstall_list_is_gathered_off_the_ui_thread() {
        let (_root, mut state) = state("removal");
        state.toggle_removal_inventory();
        assert!(state.removal_listing() && state.removal_inventory().is_none());
        for _ in 0..500 {
            state.poll_tasks();
            if !state.removal_listing() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(state.removal_inventory().is_some());
    }
}
