//! Creation, partial failure, persistence and removal safety of a task across repositories.

use std::sync::atomic::AtomicBool;

use lumen_common::testutil::TestDir;

use super::git::{WRITE_TIMEOUT, git, rev};
use super::store::FILE_NAME;
use super::*;
use crate::worktree_scan;

fn sh(dir: &Path, args: &[&str]) -> String {
    let identity = [
        "-c",
        "user.name=Ada",
        "-c",
        "user.email=ada@test.local",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.autocrlf=false",
    ];
    let mut all = identity.to_vec();
    all.extend_from_slice(args);
    let out = git(dir, &all, WRITE_TIMEOUT);
    assert!(out.is_ok(), "git {args:?}: {out:?}");
    out.unwrap_or_default()
}

/// A repository `root/name` with one commit and its own identity, so commits need no global git
/// configuration.
fn repo(root: &TestDir, name: &str) -> PathBuf {
    let path = root.join(name);
    assert!(fs::create_dir_all(&path).is_ok());
    sh(&path, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Ada"),
        ("user.email", "ada@test.local"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", "no-hooks"),
    ] {
        sh(&path, &["config", key, value]);
    }
    assert!(fs::write(path.join("readme.txt"), "one\n").is_ok());
    sh(&path, &["add", "-A"]);
    sh(&path, &["commit", "-qm", "start"]);
    lumen_common::paths::canonicalize(&path).unwrap_or(path)
}

fn choice(repo: &Path) -> Choice {
    Choice {
        repo: repo.to_path_buf(),
        default_prefix: "wt/".to_owned(),
        ..Choice::default()
    }
}

fn plan_in(data: &Path, name: &str, repos: &[&Path]) -> Result<TaskGroup, Vec<Problem>> {
    let choices: Vec<Choice> = repos.iter().map(|repo| choice(repo)).collect();
    plan(data, name, &choices, &Placement::default(), None)
}

fn plain(member: &Member, spec: &CreateSpec) -> Result<Made, String> {
    worktree_scan::create(&member.repo, spec)
        .map(|path| Made {
            path,
            warnings: Vec::new(),
        })
        .map_err(|err| err.to_string())
}

fn run_plain(data: &Path, name: &str) -> Report {
    let report = run(data, name, None, &AtomicBool::new(false), &mut plain);
    assert!(report.is_ok(), "{report:?}");
    report.unwrap_or_default()
}

fn create(data: &Path, name: &str, repos: &[&Path]) -> TaskGroup {
    let planned = plan_in(data, name, repos);
    assert!(planned.is_ok(), "{planned:?}");
    let group = planned.unwrap_or_default();
    assert!(begin(data, &group).is_ok());
    run_plain(data, name).group
}

fn kinds(data: &Path, name: &str, repos: &[&Path]) -> Vec<ProblemKind> {
    plan_in(data, name, repos)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|problem| problem.kind)
        .collect()
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    rev(repo, &format!("refs/heads/{branch}")).is_some()
}

#[test]
fn every_repository_gets_the_same_branch_with_its_own_prefix_and_the_task_is_saved() {
    let dir = TestDir::new("task-create");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    assert!(
        crate::repo_config::save(
            &b,
            &crate::repo_config::RepoSettings {
                branch_prefix: "feat/".to_owned(),
                ..Default::default()
            }
        )
        .is_ok()
    );
    let group = create(&data, "login", &[&a, &b]);
    assert!(group.complete());
    assert_eq!(group.members[0].branch, "wt/login");
    assert_eq!(group.members[1].branch, "feat/login");
    for member in &group.members {
        assert!(member.path.join("readme.txt").is_file());
        assert_eq!(
            sh(&member.path, &["branch", "--show-current"]).trim(),
            member.branch
        );
        assert!(!member.start.is_empty());
    }
    // What is on disk is what a restarted app reads.
    assert_eq!(load(&data), vec![group]);
}

#[test]
fn problems_are_found_before_anything_is_created() {
    let dir = TestDir::new("task-plan");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let folder = dir.join("notes");
    assert!(fs::create_dir_all(&folder).is_ok());
    // A dead link file stops git from finding a repository further up.
    assert!(fs::write(folder.join(".git"), "gitdir: missing\n").is_ok());

    assert_eq!(kinds(&data, "x", &[&a]), vec![ProblemKind::Count]);
    assert!(kinds(&data, "../x", &[&a, &b]).contains(&ProblemKind::Name));
    assert!(kinds(&data, "x", &[&a, &folder]).contains(&ProblemKind::NotGit));
    assert!(kinds(&data, "x", &[&a, &a]).contains(&ProblemKind::Duplicate));
    assert!(
        kinds(&data, "x", &[&a, Path::new("deploy@server:/srv/app")])
            .contains(&ProblemKind::Remote)
    );
    sh(&b, &["branch", "wt/taken"]);
    assert!(
        kinds(&data, "taken", &[&a, &b])
            .contains(&ProblemKind::BranchExists("wt/taken".to_owned()))
    );
    let occupied = dir.join("b-busy");
    assert!(fs::create_dir_all(&occupied).is_ok());
    assert!(matches!(
        kinds(&data, "busy", &[&a, &b]).as_slice(),
        [ProblemKind::FolderExists(_)]
    ));
    // Nothing was created or saved by any of these.
    assert!(load(&data).is_empty());
    assert!(!branch_exists(&a, "wt/taken"));

    create(&data, "once", &[&a, &b]);
    assert!(kinds(&data, "Once", &[&a, &b]).contains(&ProblemKind::TaskExists));
}

#[test]
fn a_failed_repository_leaves_a_resumable_task_and_no_leftovers() {
    let dir = TestDir::new("task-partial");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let group = plan_in(&data, "half", &[&a, &b]).unwrap_or_default();
    assert!(begin(&data, &group).is_ok());
    let mut fail_b = |member: &Member, spec: &CreateSpec| {
        let made = plain(member, spec)?;
        if member.label == "b" {
            Err("disk full".to_owned())
        } else {
            Ok(made)
        }
    };
    let report = run(&data, "half", None, &AtomicBool::new(false), &mut fail_b);
    let group = report.map(|report| report.group).unwrap_or_default();
    assert!(!group.complete());
    assert!(group.members[0].ready());
    assert_eq!(
        group.members[1].state,
        MemberState::Failed("disk full".to_owned())
    );
    // The half-made worktree and branch of the failed repository are gone.
    assert!(!group.members[1].path.exists());
    assert!(!branch_exists(&b, "wt/half"));
    assert_eq!(load(&data), vec![group]);

    let resumed = run_plain(&data, "half").group;
    assert!(resumed.complete());
}

#[test]
fn an_interrupted_creation_is_adopted_instead_of_failing() {
    let dir = TestDir::new("task-adopt");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let group = plan_in(&data, "crash", &[&a, &b]).unwrap_or_default();
    assert!(begin(&data, &group).is_ok());
    // The worktree exists but the record still says pending, as after a crash.
    assert!(plain(&group.members[0], &group.members[0].spec("crash", None)).is_ok());
    let report = run_plain(&data, "crash");
    assert!(report.group.complete());
    assert!(report.warnings.iter().any(|(label, _)| label == "a"));
}

#[test]
fn a_worktree_folder_deleted_by_hand_is_recreated_on_the_same_branch() {
    let dir = TestDir::new("task-deleted");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let group = create(&data, "again", &[&a, &b]);
    assert!(fs::write(group.members[1].path.join("new.txt"), "n\n").is_ok());
    assert_eq!(commit_all(&group.members[1], "keep"), Ok(true));
    assert!(fs::remove_dir_all(&group.members[1].path).is_ok());
    assert!(!inspect(&group.members[1]).exists);

    let report = run_plain(&data, "again");
    assert!(report.group.complete());
    assert!(group.members[1].path.join("new.txt").is_file());
}

#[test]
fn rolling_back_a_partial_task_removes_only_what_it_created() {
    let dir = TestDir::new("task-rollback");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let group = plan_in(&data, "undo", &[&a, &b]).unwrap_or_default();
    assert!(begin(&data, &group).is_ok());
    let mut only_a = |member: &Member, spec: &CreateSpec| {
        if member.label == "a" {
            plain(member, spec)
        } else {
            Err("no".to_owned())
        }
    };
    assert!(run(&data, "undo", None, &AtomicBool::new(false), &mut only_a).is_ok());
    // Someone else's branch and folder under the failed repository's names must survive.
    let foreign = load(&data)[0].members[1].path.clone();
    sh(&b, &["branch", "wt/undo"]);
    assert!(fs::create_dir_all(&foreign).is_ok());
    assert!(fs::write(foreign.join("mine.txt"), "mine").is_ok());

    let removal = remove(&data, "undo", false);
    assert!(removal.is_ok(), "{removal:?}");
    assert!(load(&data).is_empty());
    assert!(!group.members[0].path.exists());
    assert!(!branch_exists(&a, "wt/undo"));
    assert!(branch_exists(&b, "wt/undo"));
    assert!(foreign.join("mine.txt").is_file());
}

#[test]
fn removal_never_deletes_uncommitted_or_ignored_work_without_force() {
    let dir = TestDir::new("task-safety");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    assert!(fs::write(b.join(".gitignore"), "secret.env\n").is_ok());
    sh(&b, &["add", "-A"]);
    sh(&b, &["commit", "-qm", "ignore"]);
    let group = create(&data, "keep", &[&a, &b]);
    let (first, second) = (group.members[0].path.clone(), group.members[1].path.clone());
    assert!(fs::write(first.join("readme.txt"), "edited\n").is_ok());
    assert!(fs::write(second.join("secret.env"), "value").is_ok());

    let refused = remove(&data, "keep", false);
    let Err(RemoveError::Unsaved(work)) = refused else {
        panic!("removal was not refused");
    };
    assert_eq!(work.len(), 2);
    assert_eq!(work[0].changes, 1);
    assert_eq!(work[1].ignored, vec!["secret.env".to_owned()]);
    // Nothing at all was removed, the clean parts included.
    assert!(first.is_dir() && second.is_dir());
    assert_eq!(load(&data).len(), 1);

    let forced = remove(&data, "keep", true);
    assert!(forced.is_ok(), "{forced:?}");
    assert!(!first.exists() && !second.exists());
}

#[test]
fn a_branch_with_unmerged_commits_survives_removal() {
    let dir = TestDir::new("task-commits");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let group = create(&data, "work", &[&a, &b]);
    assert!(fs::write(group.members[0].path.join("new.txt"), "n\n").is_ok());
    assert_eq!(commit_all(&group.members[0], "add"), Ok(true));
    assert_eq!(commit_all(&group.members[1], "add"), Ok(false));
    // Only what a filter of the repository takes out was added: there is nothing to commit.
    let member = &group.members[1].path;
    sh(member, &["config", "filter.strip.clean", "sed '/LOCAL/d'"]);
    let tracked = sh(member, &["ls-files"]);
    let tracked = tracked.lines().next().unwrap_or_default();
    let text = fs::read_to_string(member.join(tracked)).unwrap_or_default();
    let attributes = b.join(".git/info/attributes");
    assert!(fs::write(attributes, format!("{tracked} filter=strip\n")).is_ok());
    assert!(fs::write(member.join(tracked), format!("{text}LOCAL\n")).is_ok());
    assert_eq!(commit_all(&group.members[1], "add"), Ok(false));
    assert!(fs::write(member.join(tracked), text).is_ok());
    sh(member, &["add", "-A"]);
    let status = inspect(&group.members[0]);
    assert_eq!(status.commits, 1);
    assert!(status.files.is_empty());

    let removal = remove(&data, "work", false).unwrap_or_default();
    assert_eq!(
        removal.kept_branches,
        vec![("a".to_owned(), "wt/work".to_owned())]
    );
    assert!(branch_exists(&a, "wt/work"));
    assert!(!branch_exists(&b, "wt/work"));
}

#[test]
fn push_publishes_the_task_branch() {
    let dir = TestDir::new("task-push");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let server = dir.join("server.git");
    assert!(fs::create_dir_all(&server).is_ok());
    sh(&server, &["init", "-q", "--bare"]);
    sh(&a, &["remote", "add", "origin", &server.to_string_lossy()]);
    let group = create(&data, "ship", &[&a, &b]);
    assert!(fs::write(group.members[0].path.join("new.txt"), "n\n").is_ok());
    assert_eq!(commit_all(&group.members[0], "add"), Ok(true));
    assert_eq!(push(&group.members[0]), Ok(()));
    assert!(rev(&server, "refs/heads/wt/ship").is_some());
    // A repository without a remote says so.
    assert!(push(&group.members[1]).is_err());
}

#[test]
fn only_the_other_worktrees_of_the_same_task_are_shared() {
    let dir = TestDir::new("task-roots");
    let (data, a, b) = (dir.join("data"), repo(&dir, "a"), repo(&dir, "b"));
    let c = repo(&dir, "c");
    let one = create(&data, "one", &[&a, &b]);
    create(&data, "two", &[&a, &c]);
    let groups = load(&data);
    let shared = |folder: &Path| -> Vec<PathBuf> {
        sibling_members(&groups, folder)
            .into_iter()
            .map(|member| member.path.clone())
            .collect()
    };
    assert_eq!(
        shared(&one.members[0].path),
        vec![one.members[1].path.clone()]
    );
    // The main checkouts and unrelated folders belong to no task.
    assert!(shared(&a).is_empty());
    assert!(shared(&dir).is_empty());
    // A folder that replaced a removed worktree is not shared.
    let gone = one.members[1].path.clone();
    sh(&b, &["worktree", "remove", &gone.to_string_lossy()]);
    assert!(fs::create_dir_all(&gone).is_ok());
    assert!(shared(&one.members[0].path).is_empty());
}

#[test]
fn a_broken_task_file_keeps_a_copy_before_it_is_overwritten() {
    let dir = TestDir::new("task-corrupt");
    let file = dir.join(FILE_NAME);
    assert!(fs::write(&file, "{not json").is_ok());
    assert!(load(&dir).is_empty());
    let copy = lumen_core::fsutil::corrupt_copy_path(&file);
    assert_eq!(fs::read_to_string(copy).ok().as_deref(), Some("{not json"));
}

#[test]
fn remote_specs_are_told_apart_from_local_paths() {
    for remote in ["ssh://host/repo", "user@host:/srv/app", "host:app"] {
        assert!(is_remote_spec(remote), "{remote}");
    }
    for local in ["/srv/app", "./app", "C:\\work\\app", "file:///srv/app"] {
        assert!(!is_remote_spec(local), "{local}");
    }
}

/// Windows deletes no folder a process works in, and Lumen's own reads of a worktree may still run,
/// or just start, when the person removes it.
#[test]
fn a_worktree_is_removed_once_a_running_read_of_it_ended() {
    use std::io::{BufRead as _, Write as _};

    let root = TestDir::with_prefix("lumen-task-group", "held").canonical();
    let repo = repo(&root, "a");
    for name in ["running", "starting"] {
        let path = root.join(name);
        let text = path.to_string_lossy();
        sh(&repo, &["worktree", "add", "-q", "-b", name, &text]);
        // Answers names until its input closes.
        let mut reader = lumen_common::proc::git_in(&path, &["cat-file", "--batch-check"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("git starts");
        let mut input = reader.stdin.take().expect("its input");
        if name == "running" {
            writeln!(input, "HEAD").expect("a question");
            let mut answer = String::new();
            let output = reader.stdout.take().expect("its output");
            let read = std::io::BufReader::new(output).read_line(&mut answer);
            assert!(read.is_ok() && answer.contains("commit"), "{answer}");
        }
        let ends = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(1));
            drop(input);
            reader.wait()
        });
        let removed = worktree_scan::remove(&repo, &path, None, false);
        assert!(ends.join().is_ok_and(|ended| ended.is_ok()));
        assert!(removed.is_ok(), "{name}: {removed:?}");
        assert!(!path.exists(), "{name}");
        let listed = sh(&repo, &["worktree", "list"]);
        assert!(!listed.contains(name), "{listed}");
    }
}
