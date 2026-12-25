//! Cleanup sweep: removes finished bot worktrees. A worktree is kept when it has uncommitted
//! changes; otherwise it is removed when its branch is merged or its last commit is older than
//! the idle limit. Unmerged branches are kept.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::{Bot, BotScope};
use crate::store::BotStore;

/// Days a clean unmerged bot worktree may sit before it is removed.
pub const IDLE_DAYS: u32 = 7;

/// One removed worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cleaned {
    pub bot_id: String,
    pub path: PathBuf,
    pub branch: String,
    /// `merged` or `idle`.
    pub reason: &'static str,
}

/// What a sweep changed and what it kept for a reason.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub removed: Vec<Cleaned>,
    pub kept_dirty: usize,
    pub kept_other: usize,
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn git_ok(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Whether work was ever committed on `branch`, and when the branch last moved.
fn branch_history(root: &Path, branch: &str) -> (bool, u64) {
    let reference = format!("refs/heads/{branch}");
    let log = git(
        root,
        &[
            "reflog",
            "show",
            "--date=unix",
            "--format=%gd %gs",
            &reference,
        ],
    )
    .unwrap_or_default();
    let mut worked = false;
    let mut touched = 0;
    for line in log.lines() {
        let Some((entry, subject)) = line.split_once(' ') else {
            continue;
        };
        worked |= ["commit", "cherry-pick", "revert"]
            .iter()
            .any(|verb| subject.starts_with(verb));
        let at = entry
            .rsplit_once("@{")
            .and_then(|(_, rest)| rest.trim_end_matches('}').parse::<u64>().ok());
        touched = touched.max(at.unwrap_or(0));
    }
    (worked, touched)
}

/// The worktree folder a bot with worktree scope uses (`<repo>-bot-<folder>`).
#[must_use]
pub fn bot_worktree(bot: &Bot) -> Option<(PathBuf, PathBuf, String, String)> {
    let BotScope::Worktree { repo, base } = &bot.scope else {
        return None;
    };
    let root = PathBuf::from(repo);
    let spec = lumen_workspace::worktree_scan::CreateSpec {
        name: format!("bot-{}", bot.folder),
        branch: format!("bot/{}", bot.folder),
        base: base.clone(),
        ..Default::default()
    };
    let dest = spec.destination(&root)?;
    Some((root, dest, spec.branch, base.clone()))
}

/// Remove finished worktrees of `bots`. Safe to call when git is missing: nothing is removed and
/// the worktrees are counted as kept.
#[must_use]
pub fn sweep(bots: &[Bot], _store: &BotStore, now: u64, idle_days: u32) -> SweepReport {
    let mut report = SweepReport::default();
    let idle_limit = u64::from(idle_days) * 86_400;
    for bot in bots {
        let Some((root, dest, branch, base)) = bot_worktree(bot) else {
            continue;
        };
        if !dest.is_dir() || !root.is_dir() {
            continue;
        }
        let Some(current) = git(&dest, &["rev-parse", "--abbrev-ref", "HEAD"]) else {
            report.kept_other += 1;
            continue;
        };
        if current.trim() != branch {
            report.kept_other += 1;
            continue;
        }
        let Some(status) = git(&dest, &["status", "--porcelain"]) else {
            report.kept_other += 1;
            continue;
        };
        if !status.trim().is_empty() {
            report.kept_dirty += 1;
            continue;
        }
        // Ignored files (`.env`, local databases) would vanish with the folder.
        if !lumen_workspace::worktree_scan::ignored_losses(&dest).is_ok_and(|lost| lost.is_empty())
        {
            report.kept_dirty += 1;
            continue;
        }
        let base_ref = if base.trim().is_empty() {
            "HEAD".to_owned()
        } else {
            base.trim().to_owned()
        };
        // A branch nothing was committed to is an ancestor of its base without being finished.
        let (worked, touched) = branch_history(&root, &branch);
        let merged = worked && git_ok(&root, &["merge-base", "--is-ancestor", &branch, &base_ref]);
        let last = git(&dest, &["log", "-1", "--format=%ct"])
            .and_then(|text| text.trim().parse::<u64>().ok())
            .unwrap_or(now)
            .max(touched);
        let idle = idle_limit > 0 && now.saturating_sub(last) >= idle_limit;
        if !merged && !idle {
            report.kept_other += 1;
            continue;
        }
        let dest_text = dest.to_string_lossy().into_owned();
        if !git_ok(&root, &["worktree", "remove", &dest_text]) {
            report.kept_other += 1;
            continue;
        }
        if merged {
            // `-d` refuses unmerged branches, so an unexpected state keeps the branch.
            let _ = git_ok(&root, &["branch", "-d", &branch]);
        }
        report.removed.push(Cleaned {
            bot_id: bot.id.clone(),
            path: dest,
            branch,
            reason: if merged { "merged" } else { "idle" },
        });
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BotScope;
    use lumen_core::testutil::TestDir;

    fn run_git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?} failed");
    }

    fn repo_with_worktree(dir: &TestDir) -> (PathBuf, Bot) {
        let root = dir.join("repo");
        std::fs::create_dir_all(&root).expect("repo dir");
        run_git(&root, &["init"]);
        run_git(&root, &["config", "user.email", "bot@lumen.local"]);
        run_git(&root, &["config", "user.name", "Lumen"]);
        std::fs::write(root.join("README.md"), "repo\n").expect("write");
        run_git(&root, &["add", "."]);
        run_git(&root, &["commit", "-m", "init"]);
        let bot = Bot {
            id: "b1".into(),
            name: "Ada".into(),
            folder: "ada".into(),
            scope: BotScope::Worktree {
                repo: root.to_string_lossy().into_owned(),
                base: String::new(),
            },
            ..Bot::default()
        };
        let (root_path, dest, branch, _) = bot_worktree(&bot).expect("worktree spec");
        let spec = lumen_workspace::worktree_scan::CreateSpec {
            name: format!("bot-{}", bot.folder),
            branch,
            ..Default::default()
        };
        lumen_workspace::worktree_scan::create(&root_path, &spec).expect("worktree");
        assert!(dest.is_dir());
        std::fs::write(dest.join("start.txt"), "start\n").expect("write");
        run_git(&dest, &["add", "."]);
        run_git(&dest, &["commit", "-m", "start work"]);
        (dest, bot)
    }

    #[test]
    fn dirty_worktrees_are_kept_and_merged_clean_ones_are_removed() {
        let dir = TestDir::new("bot-cleanup-merged");
        let (dest, bot) = repo_with_worktree(&dir);
        let store = BotStore::new(dir.join("bots"));
        let now = lumen_core::timeutil::now_secs();
        // Unmerged and fresh: kept.
        let report = sweep(std::slice::from_ref(&bot), &store, now, IDLE_DAYS);
        assert!(report.removed.is_empty());
        assert_eq!(report.kept_other, 1);
        // Dirty: kept even when old.
        std::fs::write(dest.join("dirty.txt"), "wip").expect("write");
        let report = sweep(
            std::slice::from_ref(&bot),
            &store,
            now + 30 * 86_400,
            IDLE_DAYS,
        );
        assert!(report.removed.is_empty());
        assert_eq!(report.kept_dirty, 1);
        // Clean and idle: removed, branch kept because it is unmerged.
        std::fs::remove_file(dest.join("dirty.txt")).expect("clean");
        let report = sweep(
            std::slice::from_ref(&bot),
            &store,
            now + 30 * 86_400,
            IDLE_DAYS,
        );
        assert_eq!(report.removed.len(), 1);
        assert_eq!(report.removed[0].reason, "idle");
        assert_eq!(report.removed[0].branch, "bot/ada");
        assert!(!dest.exists());
        let root = PathBuf::from(match &bot.scope {
            BotScope::Worktree { repo, .. } => repo,
            _ => unreachable!(),
        });
        let branches = git(&root, &["branch", "--list", "bot/ada"]).unwrap_or_default();
        assert!(branches.contains("bot/ada"));
    }

    #[test]
    fn a_new_worktree_without_commits_is_not_merged_work() {
        let dir = TestDir::new("bot-cleanup-new");
        let (_, mut bot) = repo_with_worktree(&dir);
        bot.folder = "new".into();
        let (root, dest, branch, _) = bot_worktree(&bot).expect("spec");
        let spec = lumen_workspace::worktree_scan::CreateSpec {
            name: "bot-new".into(),
            branch,
            ..Default::default()
        };
        lumen_workspace::worktree_scan::create(&root, &spec).expect("worktree");
        let store = BotStore::new(dir.join("bots"));
        let now = lumen_core::timeutil::now_secs();
        let report = sweep(std::slice::from_ref(&bot), &store, now, IDLE_DAYS);
        assert!(report.removed.is_empty(), "{report:?}");
        assert!(dest.is_dir());
    }
}
