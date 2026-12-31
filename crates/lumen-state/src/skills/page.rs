use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkillTab {
    #[default]
    All,
    Home,
    Workspace,
    Bundled,
    Plugins,
    SharedLinks,
}

impl SkillTab {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Home,
        Self::Workspace,
        Self::Bundled,
        Self::Plugins,
        Self::SharedLinks,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Home => "Home",
            Self::Workspace => "Workspace",
            Self::Bundled => "Bundled",
            Self::Plugins => "Plugins",
            Self::SharedLinks => "Shared links",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Home => "home",
            Self::Workspace => "workspace",
            Self::Bundled => "bundled",
            Self::Plugins => "plugins",
            Self::SharedLinks => "shared",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkillFilter {
    #[default]
    All,
    Skills,
    Commands,
}

impl SkillFilter {
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Skills => "Skills",
            Self::Commands => "Commands",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Skills,
            Self::Skills => Self::Commands,
            Self::Commands => Self::All,
        }
    }

    pub(super) fn matches(self, kind: SkillKind) -> bool {
        match self {
            Self::All => true,
            Self::Skills => kind == SkillKind::Skill,
            Self::Commands => kind == SkillKind::Command,
        }
    }
}

impl State {
    pub fn skills_filter(&self) -> SkillFilter {
        self.pages.skills.filter
    }

    pub fn skills_tab(&self) -> SkillTab {
        self.pages.skills.tab
    }

    pub fn skills_set_tab(&mut self, tab: SkillTab) {
        self.pages.skills.tab = tab;
        self.pages.skills.selected = 0;
    }

    /// Leave the user's home out of the list: captures must not show this machine's skills.
    pub(crate) fn skills_ignore_user(&mut self) {
        self.pages.skills.ignore_user = true;
    }

    /// True when the Remove button of the skill at `path` waits for its confirming press.
    pub fn skills_remove_armed(&self, path: &str) -> bool {
        self.pages.skills.remove_armed.as_deref() == Some(path)
    }

    /// The row's Remove button: the first press arms it, the second moves the skill to the Trash.
    #[cfg(test)]
    pub fn skills_remove_press(&mut self, path: &str) {
        if !self.skills_remove_armed(path) {
            self.pages.skills.remove_armed = Some(path.to_owned());
            return;
        }
        self.pages.skills.remove_armed = None;
        if let Err(message) = self.skills_remove_path(path) {
            self.status = StatusMessage::error(message);
        }
    }

    /// Move the user or workspace skill (its folder) or command (its file) at `path` to the
    /// Trash; `/undelete` brings it back. Returns what was removed.
    ///
    /// # Errors
    ///
    /// The reason nothing was removed.
    pub fn skills_remove_path(&mut self, path: &str) -> Result<PathBuf, String> {
        self.skills_ensure_loaded();
        let entry = self
            .pages
            .skills
            .entries
            .iter()
            .find(|entry| entry.path.to_string_lossy() == path)
            .cloned()
            .ok_or_else(|| lumen_i18n::tr("fixup.skills.remove_unknown"))?;
        if entry.scope == SkillScope::Plugin {
            return Err(lumen_i18n::tr("fixup.skills.remove_plugin"));
        }
        let target = match entry.kind {
            SkillKind::Skill => entry.path.parent().map(Path::to_path_buf),
            SkillKind::Command => Some(entry.path.clone()),
            // Project instructions are the repository's own files, not something installed.
            SkillKind::Instructions => None,
        }
        .ok_or_else(|| lumen_i18n::tr("fixup.skills.remove_unknown"))?;
        let trash = self
            .files
            .trash_dir
            .clone()
            .ok_or_else(|| lumen_i18n::tr("fixup.skills.remove_no_trash"))?;
        let trashed = lumen_workspace::file_trash::move_to_trash(&target, &trash).map_err(
            |err| match err {
                lumen_workspace::file_trash::TrashError::Unavailable => {
                    lumen_i18n::tr("fixup.skills.remove_no_trash")
                }
                lumen_workspace::file_trash::TrashError::Failed(reason) => reason,
            },
        )?;
        self.files.remember_trashed(trashed);
        self.pages.skills.installed.retain(|item| item.key != path);
        self.pages.skills.disabled.remove(path);
        self.skills_save_disabled();
        self.refresh_skills();
        self.status = StatusMessage::success(lumen_i18n::tr_args(
            "fixup.skills.removed",
            &[("name", lumen_i18n::Arg::Str(&entry.name))],
        ));
        Ok(target)
    }

    /// Entries matching the active kind filter and search query.
    pub fn skills_visible(&self) -> Vec<SkillEntry> {
        let query = self.pages.skills.query.trim().to_lowercase();
        self.pages
            .skills
            .entries
            .iter()
            .filter(|entry| self.pages.skills.filter.matches(entry.kind))
            .filter(|entry| match self.pages.skills.tab {
                SkillTab::All => true,
                SkillTab::Home => entry.scope == SkillScope::User,
                SkillTab::Workspace => entry.scope == SkillScope::Workspace,
                SkillTab::Bundled => entry.freshness != SkillFreshness::Local,
                SkillTab::Plugins => entry.scope == SkillScope::Plugin,
                SkillTab::SharedLinks => false,
            })
            .filter(|entry| {
                query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.description.to_lowercase().contains(&query)
                    || entry.source.contains(&query)
            })
            .cloned()
            .collect()
    }

    /// Every skill and command found, unfiltered (the Settings list).
    pub fn skills_all(&self) -> Vec<SkillEntry> {
        self.pages
            .skills
            .entries
            .iter()
            .filter(|entry| entry.kind != SkillKind::Instructions)
            .cloned()
            .collect()
    }

    /// Everything the page lists, instruction files included.
    pub(crate) fn skills_listed(&self) -> &[SkillEntry] {
        &self.pages.skills.entries
    }

    /// Enabled skill entries (not custom commands) for slash suggestions.
    pub(crate) fn skills_enabled_skills(&self) -> Vec<SkillEntry> {
        self.pages
            .skills
            .entries
            .iter()
            .filter(|entry| entry.kind == SkillKind::Skill && entry.enabled && !entry.review.held)
            .cloned()
            .collect()
    }

    /// Find an enabled skill by name after refreshing when the workspace changed.
    pub(crate) fn find_enabled_skill(&mut self, name: &str) -> Option<SkillEntry> {
        self.skills_ensure_loaded();
        self.pages
            .skills
            .entries
            .iter()
            .find(|entry| {
                entry.kind == SkillKind::Skill
                    && entry.enabled
                    && entry.name.eq_ignore_ascii_case(name)
            })
            .cloned()
    }

    pub fn skills_count_enabled(&self) -> (usize, usize) {
        let installed = || {
            self.pages
                .skills
                .entries
                .iter()
                .filter(|entry| entry.kind != SkillKind::Instructions)
        };
        (
            installed().filter(|entry| entry.enabled).count(),
            installed().count(),
        )
    }

    /// Select the visible entry at `index` (keyboard and click highlight).
    pub fn skills_select(&mut self, index: usize) {
        self.skills_ensure_loaded();
        let count = self.skills_visible().len();
        if count > 0 {
            self.pages.skills.selected = index.min(count.saturating_sub(1));
        }
    }

    pub(crate) fn skills_set_filter(&mut self, filter: SkillFilter) {
        self.pages.skills.filter = filter;
        self.pages.skills.selected = 0;
    }

    pub fn skills_set_query(&mut self, query: &str) {
        self.skills_ensure_loaded();
        self.pages.skills.query = query.to_owned();
        self.pages.skills.selected = 0;
    }

    pub fn skills_clear_query(&mut self) {
        self.pages.skills.query.clear();
    }

    /// Enable or disable the entry at absolute path `path`.
    pub fn skills_toggle_path(&mut self, path: &str) {
        self.skills_ensure_loaded();
        if self.pages.skills.entries.iter().any(|entry| {
            entry.kind == SkillKind::Instructions && entry.path.to_string_lossy() == path
        }) {
            return;
        }
        let key = path.to_owned();
        if self.pages.skills.disabled.contains(&key) {
            self.pages.skills.disabled.remove(&key);
        } else {
            self.pages.skills.disabled.insert(key.clone());
        }
        let enabled = !self.pages.skills.disabled.contains(&key);
        for entry in &mut self.pages.skills.entries {
            if entry.path.to_string_lossy() == key {
                entry.enabled = enabled;
            }
        }
        self.skills_save_disabled();
        self.status = StatusMessage::info(if enabled {
            lumen_i18n::tr("state.msg.skill_enabled")
        } else {
            lumen_i18n::tr("state.msg.skill_disabled")
        });
    }

    /// Publish a skill as a redacted immutable bundle and copy its link/path. A destination or
    /// packaging failure is reported and leaves the raw SKILL.md untouched (never exported raw).
    pub fn skills_share_path(&mut self, path: &str) -> Option<String> {
        let skill = Path::new(path);
        if !skill.is_file() {
            return None;
        }
        self.publish_skill_path(path)
    }

    pub fn skills_share_path_open(&self) -> Option<&str> {
        self.pages.skills.share_path.as_deref()
    }

    pub fn skills_close_share(&mut self) {
        self.pages.skills.share_path = None;
    }

    /// Editing keys for the open Skills install dialog, and Escape out of an open review; true
    /// when consumed.
    pub(crate) fn skills_page_key(&mut self, key: &KeyInput) -> bool {
        if !self.pages.skills.install_open {
            let close = matches!(key, KeyInput::Escape) && self.pages.skills.review.is_some();
            if close {
                self.pages.skills.review = None;
            }
            return close;
        }
        if matches!(key, KeyInput::Escape) {
            self.pages.skills.install_open = false;
            return true;
        }
        if matches!(key, KeyInput::Enter) {
            self.skills_install_submit();
            return true;
        }
        crate::composer_field::field::edit_field_key(&mut self.pages.skills.install_source, key)
    }
}
