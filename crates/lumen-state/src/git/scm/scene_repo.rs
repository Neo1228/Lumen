//! The fixture repository behind the live Source Control scenes.

use super::{InspectorTab, ScmLoad};
use crate::State;
use crate::workspaces::scene_git;
use lumen_git::diff::DiffLoad;

impl State {
    /// The tab on a small repository built for the scene (never pinned): the panel as a
    /// user sees it, read through the real git path.
    pub(crate) fn scene_scm_live(&mut self, open_first: bool) {
        let root = self.scene_fixture_dir("lumen-scene-repo");
        if write_scene_repo(&root).is_err() {
            return;
        }
        self.ws.cwd = root;
        self.set_inspector_tab(InspectorTab::SourceControl);
        self.settle_background_jobs(std::time::Duration::from_secs(10));
        for _ in 0..400 {
            self.tick();
            if self.scm.refresh.is_none() && self.scm.load != ScmLoad::Loading {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if open_first {
            let first = self.scm_rows().into_iter().find_map(|row| match row {
                super::ScmRow::Entry { entry, .. } => Some(entry.clone()),
                _ => None,
            });
            if let Some(entry) = first {
                self.scm_open_entry(&entry);
                for _ in 0..400 {
                    self.tick();
                    if self
                        .scm
                        .diff
                        .as_ref()
                        .is_some_and(|d| d.load != DiffLoad::Loading)
                    {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
        }
    }
}

/// Build the live scene's repository at `root`: one commit, then one staged, one modified and
/// one untracked file. Identity, dates and configuration are fixed, so every run is the same.
fn write_scene_repo(root: &std::path::Path) -> std::io::Result<()> {
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)
    };
    let git = |args: &[&str]| scene_git(root, args);
    std::fs::create_dir_all(root)?;
    git(&["init", "--quiet", "--template=", "--initial-branch=main"])?;
    // Local settings win over the user's, so the panel's own git calls read the same diff.
    for (key, value) in [
        ("core.autocrlf", "false"),
        ("core.excludesFile", ""),
        ("core.hooksPath", ".git/no-hooks"),
        ("commit.gpgsign", "false"),
        ("diff.noprefix", "false"),
        ("diff.mnemonicPrefix", "false"),
        ("diff.context", "3"),
    ] {
        git(&["config", key, value])?;
    }
    write(
        "src/retry.rs",
        "pub fn delay(attempt: u32) -> u64 {\n    let base = 100;\n    base * u64::from(attempt)\n}\n",
    )?;
    write("README.md", "# retry\n")?;
    git(&["add", "."])?;
    git(&["commit", "--quiet", "-m", "Add the retry delay"])?;
    write("docs/retry.md", "# Retry\n\nThe delay doubles.\n")?;
    git(&["add", "docs/retry.md"])?;
    write(
        "src/retry.rs",
        "pub fn delay(attempt: u32) -> u64 {\n    let base = 100;\n    base * 2u64.saturating_pow(attempt)\n}\n",
    )?;
    write("notes.txt", "try jitter next\n")
}

#[cfg(test)]
mod live_scene_tests {
    use crate::State;

    #[test]
    fn the_live_diff_scene_shows_the_same_fixture_diff_each_time() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-scene", "live");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        let mut raw = || {
            state.scene_scm_live(true);
            assert!(state.ws.cwd.starts_with(&*dir), "{:?}", state.ws.cwd);
            state.scm.diff.as_ref().map(|diff| diff.raw.clone())
        };
        let first = raw();
        assert!(first.is_some());
        assert_eq!(first, raw());
    }
}
