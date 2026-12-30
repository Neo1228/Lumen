//! `lumen worktree group`: creation, refusals, partial failure and removal safety.

use std::path::Path;

use lumen_common::testutil::{TestDir, git, init_repo};
use lumen_workspace::task_group;

use super::run_with_data_dir;

fn repo(root: &TestDir, name: &str) -> String {
    let path = root.join(name);
    assert!(std::fs::create_dir_all(&path).is_ok());
    init_repo(&path);
    assert!(std::fs::write(path.join("README.md"), "hi\n").is_ok());
    git(&path, &["add", "README.md"]);
    git(&path, &["commit", "-q", "-m", "init"]);
    path.to_string_lossy().into_owned()
}

fn group(data: &Path, args: &[&str]) -> Result<i32, String> {
    let mut all = vec!["worktree".to_owned(), "group".to_owned()];
    all.extend(args.iter().map(|arg| (*arg).to_owned()));
    run_with_data_dir(&all, Some(data)).map_err(|err| err.code().to_owned())
}

#[test]
fn a_task_is_created_listed_and_removed_only_when_nothing_is_lost() {
    let dir = TestDir::with_prefix("lumen-cli", "task").canonical();
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let create = ["create", "--name", "fix", "--repo", &a, "--repo", &b];
    assert_eq!(group(&data, &create), Ok(0));
    let tasks = task_group::load(&data);
    assert_eq!(tasks.len(), 1);
    assert!(tasks[0].complete());
    // As `worktree create`, the branch is the name unless a prefix is set.
    assert!(tasks[0].members.iter().all(|member| member.branch == "fix"));
    assert_eq!(group(&data, &["list", "--json"]), Ok(0));
    assert_eq!(group(&data, &["status", "--name", "fix"]), Ok(0));
    // The same name again is refused before anything happens.
    assert_eq!(group(&data, &create), Err("invalid_argument".to_owned()));

    let changed = tasks[0].members[1].path.join("new.txt");
    assert!(std::fs::write(&changed, "work\n").is_ok());
    assert_eq!(
        group(&data, &["remove", "--name", "fix"]),
        Err("invalid_argument".to_owned())
    );
    assert!(changed.is_file() && tasks[0].members[0].path.is_dir());
    assert_eq!(group(&data, &["remove", "--name", "fix", "--force"]), Ok(0));
    assert!(task_group::load(&data).is_empty());
    assert!(!tasks[0].members[0].path.exists() && !tasks[0].members[1].path.exists());
}

#[test]
fn a_failure_exits_with_an_error_and_resume_finishes_the_task() {
    let dir = TestDir::with_prefix("lumen-cli", "task-partial").canonical();
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    // The second repository asks for a base that does not exist yet.
    assert!(std::fs::create_dir_all(Path::new(&b).join(".lumen")).is_ok());
    assert!(
        std::fs::write(
            Path::new(&b).join(".lumen").join("repo.json"),
            r#"{"defaultBase":"release"}"#
        )
        .is_ok()
    );
    assert_eq!(
        group(
            &data,
            &["create", "--name", "half", "--repo", &a, "--repo", &b]
        ),
        Err("incomplete".to_owned())
    );
    let task = task_group::load(&data);
    assert!(task[0].members[0].ready() && !task[0].members[1].ready());

    git(Path::new(&b), &["branch", "release"]);
    assert_eq!(group(&data, &["resume", "--name", "half"]), Ok(0));
    assert!(task_group::load(&data)[0].complete());
}

#[test]
fn plain_folders_remote_hosts_and_missing_names_are_refused() {
    let dir = TestDir::with_prefix("lumen-cli", "task-refuse").canonical();
    let (data, a) = (dir.join("data"), repo(&dir, "a"));
    let folder = dir.join("notes");
    assert!(std::fs::create_dir_all(&folder).is_ok());
    assert!(std::fs::write(folder.join(".git"), "gitdir: missing\n").is_ok());
    let folder = folder.to_string_lossy().into_owned();
    for other in [folder.as_str(), "deploy@server:/srv/app"] {
        assert_eq!(
            group(
                &data,
                &["create", "--name", "x", "--repo", &a, "--repo", other]
            ),
            Err("invalid_argument".to_owned()),
            "{other}"
        );
    }
    assert_eq!(
        group(&data, &["create", "--repo", &a]),
        Err("invalid_argument".to_owned())
    );
    assert_eq!(
        group(&data, &["status", "--name", "nope"]),
        Err("not_found".to_owned())
    );
    assert!(task_group::load(&data).is_empty());
}
