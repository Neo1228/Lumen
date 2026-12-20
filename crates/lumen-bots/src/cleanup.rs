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
        let base_ref = if base.trim().is_empty() {
            "HEAD".to_owned()
        } else {
            base.trim().to_owned()
        };
        let merged = git_ok(&root, &["merge-base", "--is-ancestor", &branch, &base_ref]);
        let last = git(&dest, &["log", "-1", "--format=%ct"])
            .and_then(|text| text.trim().parse::<u64>().ok())
            .unwrap_or(now);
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
    fn merged_worktrees_are_removed_with_their_branch() {
        let dir = TestDir::new("bot-cleanup-merge");
        let (dest, bot) = repo_with_worktree(&dir);
        let store = BotStore::new(dir.join("bots"));
        let root = match &bot.scope {
            BotScope::Worktree { repo, .. } => PathBuf::from(repo),
            _ => unreachable!(),
        };
        std::fs::write(dest.join("feature.txt"), "done").expect("write");
        run_git(&dest, &["add", "."]);
        run_git(&dest, &["commit", "-m", "feature"]);
        run_git(&root, &["merge", "--no-edit", "bot/ada"]);
        let report = sweep(
            std::slice::from_ref(&bot),
            &store,
            lumen_core::timeutil::now_secs(),
            IDLE_DAYS,
        );
        assert_eq!(report.removed.len(), 1);
        assert_eq!(report.removed[0].reason, "merged");
        assert!(!dest.exists());
        let branches = git(&root, &["branch", "--list", "bot/ada"]).unwrap_or_default();
        assert!(!branches.contains("bot/ada"));
    }

    #[test]
    fn scope_other_than_worktree_is_ignored() {
        let dir = TestDir::new("bot-cleanup-none");
        let store = BotStore::new(dir.join("bots"));
        let bot = Bot {
            id: "b".into(),
            folder: "b".into(),
            ..Bot::default()
        };
        let report = sweep(&[bot], &store, 1, IDLE_DAYS);
        assert_eq!(report, SweepReport::default());
    }
}
