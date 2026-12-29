use super::*;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(super) struct SkillsFile {
    #[serde(default)]
    pub(super) disabled: Vec<String>,
    #[serde(default)]
    pub(super) installed: Vec<InstalledSkill>,
}

#[derive(Debug)]
pub(crate) struct SkillsState {
    pub(super) entries: Vec<SkillEntry>,
    pub(super) loaded_for: Option<PathBuf>,
    pub(super) disabled_loaded: bool,
    pub(super) disabled: HashSet<String>,
    pub(super) installed: Vec<InstalledSkill>,
    pub(super) freshness: HashMap<String, SkillFreshness>,
    pub(crate) filter: SkillFilter,
    pub(crate) tab: SkillTab,
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(super) ignore_user: bool,
    pub(crate) install_open: bool,
    pub(super) install_source: lumen_core::textfield::TextField,
    pub(crate) share_path: Option<String>,
    pub(super) remove_armed: Option<String>,
    /// The open review of one entry.
    pub(crate) review: Option<crate::skill_review::SkillReview>,
    /// Held items the chat was already told about.
    pub(crate) announced_held: Option<Vec<String>>,
    /// A skill is being drafted from a chat.
    pub(crate) drafting: bool,
    /// Where the unsaved draft will be saved; that save approves its contents.
    pub(crate) draft_target: Option<PathBuf>,
    /// Import preview awaiting the trust decision, with its verified archive.
    pub(crate) import_preview: Option<lumen_share::ImportPreview>,
    pub(crate) import_error: Option<String>,
}

impl Default for SkillsState {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            loaded_for: None,
            disabled_loaded: false,
            disabled: HashSet::new(),
            installed: Vec::new(),
            freshness: HashMap::new(),
            filter: SkillFilter::default(),
            tab: SkillTab::default(),
            query: String::new(),
            selected: 0,
            ignore_user: false,
            install_open: false,
            install_source: crate::workspaces::dialog::field(""),
            share_path: None,
            remove_armed: None,
            review: None,
            announced_held: None,
            drafting: false,
            draft_target: None,
            import_preview: None,
            import_error: None,
        }
    }
}

pub(super) fn unique_skill_path(dir: &Path) -> (String, PathBuf) {
    for index in 1..=9999 {
        let name = if index == 1 {
            "new-skill".to_owned()
        } else {
            format!("new-skill-{index}")
        };
        let path = dir.join(&name).join("SKILL.md");
        if !path.exists() {
            return (name, path);
        }
    }
    (
        "new-skill".to_owned(),
        dir.join("new-skill").join("SKILL.md"),
    )
}

pub(super) fn unique_command_path(dir: &Path) -> (String, PathBuf) {
    for index in 1..=9999 {
        let name = if index == 1 {
            "new-command".to_owned()
        } else {
            format!("new-command-{index}")
        };
        let path = dir.join(format!("{name}.md"));
        if !path.exists() {
            return (name, path);
        }
    }
    ("new-command".to_owned(), dir.join("new-command.md"))
}

impl State {
    pub(super) fn skills_state_path(&self) -> PathBuf {
        self.host.data_dir.join(SKILLS_STATE_FILE)
    }

    pub(super) fn skills_ensure_disabled(&mut self) {
        if self.pages.skills.disabled_loaded {
            return;
        }
        self.pages.skills.disabled_loaded = true;
        let path = self.skills_state_path();
        let Some(text) = crate::persist::read_capped_at(&path, 64 * 1024).ok() else {
            return;
        };
        if let Ok(file) = serde_json::from_str::<SkillsFile>(&text) {
            self.pages.skills.disabled = file.disabled.into_iter().collect();
            self.pages.skills.installed = file.installed;
        }
    }

    pub(super) fn skills_save_disabled(&mut self) {
        let mut list: Vec<String> = self.pages.skills.disabled.iter().cloned().collect();
        list.sort();
        let file = SkillsFile {
            disabled: list,
            installed: self.pages.skills.installed.clone(),
        };
        let Ok(text) = serde_json::to_string_pretty(&file) else {
            return;
        };
        if let Err(err) = lumen_core::fsutil::write_private(&self.skills_state_path(), text) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_save_skill_state_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
        }
    }

    /// Rescan user and workspace roots for skills and commands.
    pub fn skills_refresh(&mut self) {
        self.skills_ensure_disabled();
        let home = if self.pages.skills.ignore_user {
            None
        } else {
            lumen_common::host::home_dir()
        };
        let mut entries = scan_all(&self.ws.cwd, home.as_deref());
        entries.extend(crate::chat_context::plugin_skill_entries());
        for entry in &mut entries {
            let key = entry.path.to_string_lossy().into_owned();
            entry.enabled = !self.pages.skills.disabled.contains(&key);
            if self
                .pages
                .skills
                .installed
                .iter()
                .any(|item| item.key == key)
            {
                entry.freshness = self
                    .pages
                    .skills
                    .freshness
                    .get(&key)
                    .copied()
                    .unwrap_or(SkillFreshness::UpToDate);
            } else {
                entry.freshness = SkillFreshness::Local;
            }
        }
        entries.splice(0..0, self.instruction_entries());
        self.inspect_entries(&mut entries);
        if let Some(review) = &self.pages.skills.review
            && !entries.iter().any(|entry| entry.path == review.path)
        {
            self.pages.skills.review = None;
        }
        self.pages.skills.entries = entries;
        self.pages.skills.loaded_for = Some(self.ws.cwd.clone());
        self.pages.skills.selected = 0;
    }

    /// Force the next read to rescan (a plugin changed what it contributes).
    pub(crate) fn skills_invalidate(&mut self) {
        self.pages.skills.loaded_for = None;
    }

    pub(super) fn skills_ensure_loaded(&mut self) {
        if self.pages.skills.loaded_for.as_deref() != Some(self.ws.cwd.as_path()) {
            self.skills_refresh();
        }
    }

    /// Disabled skill paths; used to drop them from the system prompt.
    pub(crate) fn disabled_skill_paths(&mut self) -> Vec<String> {
        self.skills_ensure_disabled();
        let mut out: Vec<String> = self.pages.skills.disabled.iter().cloned().collect();
        out.sort();
        out
    }

    /// True when the workspace custom command `command` (with or without leading `/`) is disabled.
    pub(crate) fn command_is_disabled(&mut self, command: &str) -> bool {
        self.skills_ensure_loaded();
        let name = command.trim().trim_start_matches('/').to_ascii_lowercase();
        self.pages.skills.entries.iter().any(|entry| {
            entry.kind == SkillKind::Command
                && entry.scope == SkillScope::Workspace
                && entry.name.eq_ignore_ascii_case(&name)
                && !entry.enabled
        })
    }

    /// Open the share dialog for the selected skill (or the first visible one).
    pub fn skills_share_current(&mut self) -> Option<String> {
        let entries = self.skills_visible();
        let path = entries
            .get(self.pages.skills.selected)
            .filter(|entry| entry.kind != SkillKind::Instructions)
            .or_else(|| {
                entries
                    .iter()
                    .find(|entry| entry.kind != SkillKind::Instructions)
            })
            .map(|entry| entry.path.to_string_lossy().into_owned())?;
        self.skills_share_path(&path)
    }

    pub fn skills_query(&self) -> &str {
        &self.pages.skills.query
    }

    pub fn skills_selected(&self) -> usize {
        self.pages.skills.selected
    }

    /// Open a skill or command file in the editor viewer.
    pub fn skills_open_path(&mut self, path: &str) -> bool {
        let path = Path::new(path).to_path_buf();
        if !path.is_file() {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.skill_file_is_missing"));
            return false;
        }
        let as_text = path.display().to_string();
        self.close_page();
        self.open_file(&as_text);
        true
    }

    /// Create a new skill or command in the workspace `.lumen` folder from a template.
    pub fn skills_new(&mut self, kind: SkillKind) -> Option<PathBuf> {
        self.skills_ensure_disabled();
        let base = self.ws.cwd.join(lumen_core::paths::LUMEN_DIR);
        let (target, text) = match kind {
            SkillKind::Instructions => return None,
            SkillKind::Skill => {
                let (name, path) = unique_skill_path(&base.join("skills"));
                let text = skill_template(&name);
                (path, text)
            }
            SkillKind::Command => {
                let (name, path) = unique_command_path(&base.join("commands"));
                let text = command_template(&name);
                (path, text)
            }
        };
        if let Some(parent) = target.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_create_folder_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return None;
        }
        if target.exists() {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.a_skill_with_that_name_already_exists",
            ));
            return None;
        }
        if let Err(err) = lumen_core::fsutil::write_atomic(&target, text) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_create_file_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            ));
            return None;
        }
        self.skills_refresh();
        let key = target.to_string_lossy().into_owned();
        if let Some(index) = self
            .skills_visible()
            .iter()
            .position(|entry| entry.path.to_string_lossy() == key)
        {
            self.pages.skills.selected = index;
        }
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "state.msg.created_arg0_arg1",
            &[
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(kind.label().to_lowercase()))),
                ),
                (
                    "arg1",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                        &(target
                            .strip_prefix(&self.ws.cwd)
                            .unwrap_or(&target)
                            .display()),
                    )),
                ),
            ],
        ));
        self.save();
        Some(target)
    }

    /// `/skills [new|command]`: open the Skills page, optionally creating a templated file.
    pub(crate) fn slash_skills(&mut self, rest: &str) {
        self.open_skills_page();
        match rest.trim() {
            "new" | "skill" => {
                self.skills_new(SkillKind::Skill);
            }
            "command" | "cmd" => {
                self.skills_new(SkillKind::Command);
            }
            _ => {}
        }
    }

    /// Rescan skills and commands now (the page's Refresh button).
    pub fn refresh_skills(&mut self) {
        self.pages.skills.loaded_for = None;
        self.skills_refresh();
    }

    /// Open the Skills page.
    pub fn open_skills_page(&mut self) {
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.skills_refresh();
        self.route_to_page(crate::PageKind::Skills);
        self.set_focus(FocusArea::Chat);
        self.save();
    }

    /// Scene: workspace skills and commands from the three roots, with one disabled entry.
    #[allow(
        clippy::too_many_lines,
        reason = "one scene fixture / exhaustive menu router and fixture data"
    )]
    pub(crate) fn scene_skills(&mut self) {
        // The scene installs and mutates skills on disk; parallel scene renders (dark, light, ko,
        // determinism shards) must not share one fixture directory.
        static SCENE_SKILLS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _scene_guard = SCENE_SKILLS_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _file_guard = lumen_core::fsutil::FileLock::acquire(
            &std::env::temp_dir().join("lumen-scene-skills.lock"),
            std::time::Duration::from_secs(30),
        );
        // Never write fixtures into a source checkout: when the working directory
        // sits inside a git worktree (tests, tooling), use a stable temp folder.
        let inside_checkout = self.ws.cwd.ancestors().any(|dir| dir.join(".git").exists());
        let root = if inside_checkout {
            std::env::temp_dir().join("lumen-scene-workspace")
        } else {
            self.ws.cwd.join("scene-workspace")
        };
        let files: [(&str, &str); 5] = [
            (
                ".claude/skills/release-notes/SKILL.md",
                "---\nname: release-notes\ndescription: Draft release notes from merged changes and tag them by area.\n---\n\nRead the recent changes and write the notes.\n",
            ),
            (
                ".agents/skills/rust-review/SKILL.md",
                "---\nname: rust-review\ndescription: Review Rust changes for ownership, error handling and test coverage.\n---\n\nInspect the diff with a Rust reviewer's checklist.\n",
            ),
            (
                ".lumen/skills/code-audit/SKILL.md",
                "---\nname: code-audit\ndescription: Audit a module for dead code, duplicated helpers and missing bounds checks.\n---\n\nWalk the module file by file.\n",
            ),
            (
                ".claude/commands/review.md",
                "---\ndescription: Review the staged diff and list findings by severity.\nargument-hint: <path>\n---\n\nReview $ARGUMENTS for bugs and missing tests.\n",
            ),
            (
                ".lumen/commands/changelog.md",
                "---\ndescription: Add an unreleased entry to CHANGELOG.md for the current changes.\n---\n\nWrite the changelog entry.\n",
            ),
        ];
        for (relative, body) in files {
            let path = root.join(relative);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&path, body);
        }
        self.pages.skills.ignore_user = true;
        self.ws.cwd = root.clone();
        self.pages.skills.loaded_for = None;
        self.skills_refresh();
        if let Some(path) = self
            .pages
            .skills
            .entries
            .iter()
            .find(|entry| entry.name == "rust-review")
            .map(|entry| entry.path.to_string_lossy().into_owned())
        {
            self.skills_toggle_path(&path);
            if let Some(path) = self
                .pages
                .skills
                .entries
                .iter()
                .find(|entry| entry.name == "rust-review")
                .map(|entry| entry.path.to_string_lossy().into_owned())
            {
                // Leave rust-review disabled for the capture (toggle once more if it came back on).
                if !self
                    .pages
                    .skills
                    .entries
                    .iter()
                    .any(|entry| entry.name == "rust-review" && !entry.enabled)
                {
                    self.skills_toggle_path(&path);
                }
            }
        }
        // Seed one installed skill with an available update: install from a local source, then
        // change the source and run the freshness check. Clear any copy a previous scene run left.
        let dest_root = root.join(lumen_core::paths::LUMEN_DIR).join("skills");
        if let Ok(entries) = fs::read_dir(&dest_root) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("release-digest")
                {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
        let mut installed_clean = false;
        if let Some(store_path) = self
            .pages
            .skills
            .installed
            .iter()
            .position(|item| item.key.contains("release-digest"))
        {
            let _ = store_path;
            installed_clean = true;
        }
        if installed_clean {
            self.pages
                .skills
                .installed
                .retain(|item| !item.key.contains("release-digest"));
            self.skills_save_disabled();
        }
        let source = root.join("sources").join("release-digest");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: release-digest\ndescription: Summarize merged changes into a release digest.\n---\n\nDraft the release digest.\n",
        );
        let _ = self.skills_install_from(&source.to_string_lossy());
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: release-digest\ndescription: Summarize merged changes into a release digest.\n---\n\nDraft the release digest with owners and links.\n",
        );
        let _ = self.skills_check_updates();
        self.pages.skills.install_open = false;
        self.pages.skills.share_path = None;
        self.pages.skills.filter = SkillFilter::All;
        self.pages.skills.selected = 0;
        self.route_to_page(crate::PageKind::Skills);
    }
}
