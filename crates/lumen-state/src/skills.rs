//! Skills and custom slash commands from `.claude`, `.agents` and `.lumen` (user and workspace):
//! discovery, descriptions, enable/disable state in `skills-state.json`, opening the file, and
//! creating a new skill or command from a template.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use lumen_input::KeyInput;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;
use lumen_workspace::content_pins::{self, Snapshot};

use lumen_workspace::skills::{
    SkillEntry, SkillFreshness, SkillKind, SkillScope, command_template, frontmatter_value,
    scan_all, skill_template, sorted_children, split_frontmatter,
};

mod install;
mod page;
mod state;
pub use install::InstalledSkill;
#[cfg(test)]
use install::*;
pub use page::{SkillFilter, SkillTab};
pub(crate) use state::SkillsState;

/// File in the data directory holding disabled skill and command paths.
pub(crate) const SKILLS_STATE_FILE: &str = "skills-state.json";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_install_from_path_checks_freshness_updates_and_shares() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-skills", "skills-install");
        let ws = dir.join("ws");
        let _ = fs::create_dir_all(&ws);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        let source = dir.join("upstream/my-skill");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: my-skill\ndescription: Installed skill\n---\nBody\n",
        );
        let target = state
            .skills_install_from(&source.to_string_lossy())
            .expect("install local skill");
        assert!(target.is_file(), "{}", target.display());
        let key = target.to_string_lossy().into_owned();
        state.skills_refresh();
        let entry = state
            .skills_visible()
            .into_iter()
            .find(|entry| entry.name == "my-skill")
            .expect("installed entry");
        assert_eq!(entry.freshness, SkillFreshness::UpToDate);
        assert!(state.skills_is_installed(&key));
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: my-skill\ndescription: Installed skill\n---\nChanged body\n",
        );
        assert_eq!(state.skills_check_updates(), 1);
        state.skills_refresh();
        assert_eq!(
            state.skills_freshness_for(&key),
            SkillFreshness::UpdateAvailable
        );
        assert!(state.skills_update_path(&key));
        let updated = fs::read_to_string(&target).unwrap_or_default();
        assert!(updated.contains("Changed body"), "{updated}");
        assert_eq!(state.skills_freshness_for(&key), SkillFreshness::UpToDate);
        let share = state.skills_share_path(&key).expect("share file");
        assert!(Path::new(&share).is_file(), "{share}");
        assert_eq!(state.skills_share_path_open(), Some(share.as_str()));
        state.skills_close_share();
        assert!(state.skills_share_path_open().is_none());
    }

    #[test]
    fn skills_update_checks_run_on_a_worker_and_land_on_a_poll() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-skills", "skills-task");
        let ws = dir.join("ws");
        let _ = fs::create_dir_all(&ws);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        let source = dir.join("upstream/task-skill");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: task-skill\ndescription: Installed skill\n---\nBody\n",
        );
        let target = state
            .skills_install_from(&source.to_string_lossy())
            .expect("install local skill");
        let key = target.to_string_lossy().into_owned();
        let _ = fs::write(
            source.join("SKILL.md"),
            "---\nname: task-skill\ndescription: Installed skill\n---\nChanged\n",
        );
        state.skills_check_updates_task();
        assert!(
            state.has_running_tasks(),
            "the check runs off the UI thread"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while state.has_running_tasks() && std::time::Instant::now() < deadline {
            state.poll_tasks();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            state.skills_freshness_for(&key),
            SkillFreshness::UpdateAvailable
        );
    }

    #[test]
    fn a_failed_skill_copy_keeps_the_installed_folder() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-skills", "replace");
        let dest = dir.join("skill");
        let _ = fs::create_dir_all(&dest);
        let _ = fs::write(dest.join("SKILL.md"), "installed");
        assert!(replace_skill_dir(&dir.join("gone"), &dest, None).is_err());
        let kept = fs::read_to_string(dest.join("SKILL.md")).unwrap_or_default();
        assert_eq!(kept, "installed");

        let source = dir.join("new");
        let _ = fs::create_dir_all(&source);
        let _ = fs::write(source.join("SKILL.md"), "updated");
        let backup = dir.join("backup");
        assert!(replace_skill_dir(&source, &dest, Some(&backup)).is_ok());
        let now = fs::read_to_string(dest.join("SKILL.md")).unwrap_or_default();
        assert_eq!(now, "updated");
        let saved = fs::read_to_string(backup.join("SKILL.md")).unwrap_or_default();
        assert_eq!(saved, "installed");
    }
}
