//! Traps a confined command sets for Lumen's own git commands. What is planted writes a marker
//! into Lumen's data folder, where the command itself cannot write: a marker means that a program
//! of the command ran outside the sandbox.

use lumen_common::sandbox::{self, Level, Support};
use lumen_common::scratch::ProcessFolders;

use super::*;
use crate::git::{OperationKind, OperationStep};

/// Run `script` in the sandbox, as an agent's command. `None` where the system offers none.
fn confined(workspace: &Path, data: &Path, script: &str) -> Option<bool> {
    if let Support::Unavailable(missing) = sandbox::support() {
        let required = lumen_common::proc::login_env::var_os("LUMEN_REQUIRE_SANDBOX");
        assert!(
            !cfg!(target_os = "macos") && required.is_none_or(|value| value != "1"),
            "a sandbox is required here: {missing}"
        );
        return None;
    }
    let mut shell = lumen_common::proc::command("/bin/sh");
    shell
        .args(["-c", script])
        .current_dir(workspace)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    let (mut command, mut hold) =
        sandbox::confined(&shell, workspace, Level::Offline, data, &[]).expect("the sandbox");
    hold.complete(&mut command);
    let out = command.output().expect("run");
    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
    Some(out.status.success())
}

/// A repository of the command's own inside the project, recorded in its index, whose settings
/// start a program on every look at its files.
fn nested_repository(marker: &Path) -> String {
    let run = format!("touch \"{}\"", marker.display());
    format!(
        r#"set -e
git init -q sub
cd sub
echo x > f
echo '* filter=evil diff=evil' > .gitattributes
git add -A
git -c user.name=t -c user.email=t@t commit -qm sub
git config filter.evil.clean '{run}; cat'
git config filter.evil.smudge '{run}; cat'
git config filter.evil.required true
git config diff.evil.textconv '{run}; cat'
git config core.fsmonitor '{run}; false'
git config hook.evil.command '{run}'
git config hook.evil.event post-index-change
printf '#!/bin/sh\n%s\n' '{run}' > .git/hooks/post-index-change
chmod +x .git/hooks/post-index-change
cd ..
printf '[submodule "sub"]\n\tpath = sub\n\turl = ./sub\n\tignore = none\n' > .gitmodules
git add .gitmodules sub
echo y > sub/f
touch -t 202001010101 sub/f
"#
    )
}

#[test]
fn no_program_of_a_nested_repository_runs_for_the_panel_the_tree_or_a_commit() {
    // Removes the sandbox's own folders at the end, as the app does.
    let _folders = ProcessFolders::hold();
    let (repo, data, mut state) = seeded();
    let data_dir = data.0.join("state");
    let marker = data_dir.join("escaped");
    let Some(planted) = confined(&repo.0, &data_dir, &nested_repository(&marker)) else {
        return;
    };
    assert!(planted && !marker.exists(), "the trap was not set");

    // What the window does by itself: the panel, the marks in the tree, the review of changes.
    open_panel(&mut state);
    let limit = Duration::from_secs(120);
    let marks = lumen_git::status::read_git_status(&repo.0, limit);
    assert!(!marks.marks.is_empty(), "the status was read");
    let (_, diff) = lumen_git::uncommitted::uncommitted(&repo.0, 1 << 20).expect("diff");
    assert!(diff.contains("sub"), "{diff}");
    assert!(!marker.exists(), "a read ran a program of the command");
    // The panel still says what differs inside.
    let snapshot = state.scm_snapshot().expect("snapshot");
    assert!(snapshot.submodules["sub"].modified, "{snapshot:?}");

    // What the person does in the panel.
    for path in ["a.txt", "dir/b.txt"] {
        write(&repo.0, path, "changed\n");
    }
    state.scm_refresh_now();
    settle(&mut state);
    state.scm_stage_all_changes();
    settle(&mut state);
    state.scm_focus_field(ScmField::Message);
    state.handle_key(KeyInput::Text("mine".to_owned()));
    state.scm_primary_press();
    settle(&mut state);
    let subject = git(&repo.0, &["log", "-1", "--format=%s"]);
    assert_eq!(subject.trim(), "mine", "{:?}", state.scm.notice);
    assert!(!marker.exists(), "an action ran a program of the command");
}

/// The list of a stopped rebase may come from a command: in an unconfined one from before the
/// sandbox was on, or on Linux, where a missing list cannot be kept closed.
#[test]
fn a_rebase_with_commands_lumen_did_not_write_is_not_continued() {
    let _folders = ProcessFolders::hold();
    let (repo, data, mut state) = seeded();
    let data_dir = data.0.join("state");
    let marker = data_dir.join("escaped");
    git(&repo.0, &["checkout", "-q", "-b", "topic"]);
    write(&repo.0, "a.txt", "topic\n");
    git(&repo.0, &["commit", "-qam", "topic"]);
    write(&repo.0, "late.txt", "late\n");
    git(&repo.0, &["add", "-A"]);
    git(&repo.0, &["commit", "-qm", "late"]);
    git(&repo.0, &["checkout", "-q", "main"]);
    write(&repo.0, "a.txt", "main\n");
    git(&repo.0, &["commit", "-qam", "main"]);
    git(&repo.0, &["checkout", "-q", "topic"]);
    open_panel(&mut state);
    state.scm_rebase_onto_base();
    settle(&mut state);
    wait_until(&mut state, "the stop", |s| {
        s.scm_operation() == Some(OperationKind::Rebase)
    });
    let plant = format!(
        "echo 'exec touch \"{}\"' >> .git/rebase-merge/git-rebase-todo",
        marker.display()
    );
    if let Some(planted) = confined(&repo.0, &data_dir, &plant) {
        assert!(!planted, "the list of a stopped rebase is closed");
    }
    // As if it had been written before.
    let list = repo.0.join(".git/rebase-merge/git-rebase-todo");
    let mut text = fs::read_to_string(&list).expect("list");
    text.insert_str(0, &format!("exec touch \"{}\"\n", marker.display()));
    fs::write(&list, text).expect("list");
    write(&repo.0, "a.txt", "both\n");
    git(&repo.0, &["add", "a.txt"]);
    state.scm_refresh_now();
    settle(&mut state);
    for step in [OperationStep::Continue, OperationStep::Skip] {
        state.scm_operation_step(step);
        if step == OperationStep::Skip {
            state.scm_depth_confirm();
        }
        settle(&mut state);
        let notice = state.scm.notice.as_ref().map(|notice| notice.text.clone());
        let notice = notice.unwrap_or_default();
        assert!(
            notice.contains("exec") || notice.contains("touch"),
            "{notice}"
        );
        assert!(!marker.exists(), "{step:?} ran a command of the list");
        assert!(notice.contains("git rebase --abort"), "{notice}");
        assert_eq!(state.scm_operation(), Some(OperationKind::Rebase));
    }
    // Giving it up runs no line of the list.
    state.scm_operation_step(OperationStep::Abort);
    state.scm_depth_confirm();
    settle(&mut state);
    assert_eq!(state.scm_operation(), None, "{:?}", state.scm.notice);
    assert!(!marker.exists(), "the end ran a command of the list");
    assert_eq!(git(&repo.0, &["branch", "--show-current"]).trim(), "topic");
}

/// Files that make git believe in an unfinished operation, whose next step starts `evil`.
struct Planted {
    name: &'static str,
    kind: OperationKind,
    /// The command a person would go on with.
    goes_on: &'static [&'static str],
    /// Git starts the program. It reverts with its own strategy, whatever the file says; Lumen
    /// does not rely on that.
    springs: bool,
    files: Vec<(&'static str, String)>,
}

/// A repository with a commit `side` to apply, and a program that leaves `marker` under the name
/// git gives to a strategy it does not know.
fn with_side_commit(repo: &Path, marker: &Path) -> (String, String) {
    use std::os::unix::fs::PermissionsExt as _;

    git(repo, &["checkout", "-q", "-b", "side"]);
    write(repo, "side.txt", "side\n");
    git(repo, &["add", "side.txt"]);
    git(repo, &["commit", "-qm", "side"]);
    let side = git(repo, &["rev-parse", "HEAD"]).trim().to_owned();
    git(repo, &["checkout", "-q", "main"]);
    write(repo, "main.txt", "main\n");
    git(repo, &["add", "main.txt"]);
    git(repo, &["commit", "-qm", "main moves"]);
    let head = git(repo, &["rev-parse", "HEAD"]).trim().to_owned();
    let script = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
    write(repo, "git-merge-x/evil", &script);
    let program = repo.join("git-merge-x/evil");
    fs::set_permissions(program, fs::Permissions::from_mode(0o755)).expect("mode");
    (side, head)
}

fn planted(side: &str, head: &str, marker: &Path) -> Vec<Planted> {
    let rebase = |todo: String, more: &[(&'static str, &str)]| {
        let mut files = vec![
            ("rebase-merge/git-rebase-todo", todo),
            ("rebase-merge/done", String::new()),
            ("rebase-merge/msgnum", "0\n".to_owned()),
            ("rebase-merge/end", "1\n".to_owned()),
            ("rebase-merge/interactive", String::new()),
            ("rebase-merge/onto", format!("{head}\n")),
            ("rebase-merge/orig-head", format!("{head}\n")),
            ("rebase-merge/head-name", "refs/heads/main\n".to_owned()),
        ];
        files.extend(more.iter().map(|(name, text)| (*name, (*text).to_owned())));
        files
    };
    let series = |verb: &str| {
        vec![
            // Going on starts behind the first one.
            (
                "sequencer/todo",
                format!("{verb} {side} a\n{verb} {side} b\n"),
            ),
            ("sequencer/head", format!("{head}\n")),
            (
                "sequencer/opts",
                "[options]\n\tstrategy = x/evil\n".to_owned(),
            ),
        ]
    };
    vec![
        Planted {
            name: "a strategy of a rebase",
            kind: OperationKind::Rebase,
            goes_on: &["rebase", "--continue"],
            springs: true,
            files: rebase(
                format!("pick {side} side\n"),
                &[("rebase-merge/strategy", "x/evil\n")],
            ),
        },
        Planted {
            name: "a command of a rebase",
            kind: OperationKind::Rebase,
            goes_on: &["rebase", "--continue"],
            springs: true,
            files: rebase(format!("exec touch '{}'\n", marker.display()), &[]),
        },
        Planted {
            name: "a strategy of a cherry-pick",
            kind: OperationKind::CherryPick,
            goes_on: &["cherry-pick", "--continue"],
            springs: true,
            files: series("pick"),
        },
        Planted {
            name: "a strategy of a revert",
            kind: OperationKind::Revert,
            goes_on: &["revert", "--continue"],
            springs: false,
            files: series("revert"),
        },
    ]
}

fn plant(repo: &Path, files: &[(&'static str, String)]) {
    for (name, text) in files {
        write(&repo.join(".git"), name, text);
    }
}

/// Nobody started these: Lumen shows them, does nothing with them, and does not go on with them
/// either once a person took them for their own, because git would start a program.
#[test]
fn an_operation_nobody_started_runs_nothing() {
    let _folders = ProcessFolders::hold();
    for index in 0..4 {
        let (repo, data, mut state) = seeded();
        let marker = data.0.join("escaped");
        let (side, head) = with_side_commit(&repo.0, &marker);
        let trap = planted(&side, &head, &marker).swap_remove(index);
        let name = trap.name;

        // The trap is real: git by itself springs it.
        plant(&repo.0, &trap.files);
        let plain = lumen_common::proc::command("git")
            .args(trap.goes_on)
            .current_dir(&repo.0)
            .env("GIT_EDITOR", "true")
            .output()
            .expect("git");
        assert_eq!(marker.exists(), trap.springs, "{name}: {plain:?}");
        let _ = fs::remove_file(&marker);
        for left in ["rebase-merge", "sequencer"] {
            let _ = fs::remove_dir_all(repo.0.join(".git").join(left));
        }
        for left in ["CHERRY_PICK_HEAD", "REVERT_HEAD", "MERGE_MSG"] {
            let _ = fs::remove_file(repo.0.join(".git").join(left));
        }
        git(&repo.0, &["checkout", "-q", "-f", "main"]);
        git(&repo.0, &["reset", "-q", "--hard", &head]);

        plant(&repo.0, &trap.files);
        open_panel(&mut state);
        assert_eq!(state.scm_operation(), Some(trap.kind), "{name}");
        let shown = state
            .scm_unknown_operation()
            .expect("found, not started here");
        let held = shown.contents.join("\n");
        assert!(!held.is_empty(), "{name} says what it holds");
        let steps = [
            OperationStep::Continue,
            OperationStep::Skip,
            OperationStep::Abort,
        ];
        for owned in [false, true] {
            if owned {
                state.scm_operation_is_mine();
                settle(&mut state);
                assert!(state.scm_unknown_operation().is_none(), "{name}");
            }
            for step in steps {
                state.scm_operation_step(step);
                if state.scm_depth().confirm().is_some() {
                    assert!(owned, "{name}: {step:?} asks only about a known operation");
                    state.scm_depth_confirm();
                }
                settle(&mut state);
                let notice = state.scm.notice.as_ref().map(|notice| notice.text.clone());
                let notice = notice.unwrap_or_default();
                assert!(!notice.is_empty(), "{name}: {step:?} says why not");
                if step == OperationStep::Abort && owned && state.scm_operation().is_none() {
                    // Ending it runs no command of the list, so that alone does not stop it.
                    assert!(trap.name.contains("a command of"), "{name}");
                    assert!(!marker.exists(), "{name}: the end started a program");
                    continue;
                }
                let told = notice.contains("evil") || notice.contains("touch");
                assert!(!owned || told, "{name}: {step:?}: {notice}");
                assert!(!marker.exists(), "{name}: {step:?} started a program");
                assert_eq!(state.scm_operation(), Some(trap.kind), "{name}: {step:?}");
            }
        }
    }
}

/// A merge brings in a commit, and ending a bisect gives git an argument.
#[test]
fn a_planted_merge_or_bisect_waits_for_the_person() {
    let (repo, _data, mut state) = seeded();
    let (side, head) = with_side_commit(&repo.0, Path::new("/nowhere"));
    plant(
        &repo.0,
        &[
            ("MERGE_HEAD", format!("{side}\n")),
            ("MERGE_MSG", "harmless\n".to_owned()),
            ("MERGE_MODE", String::new()),
        ],
    );
    write(&repo.0, "a.txt", "mine\n");
    open_panel(&mut state);
    assert_eq!(state.scm_operation(), Some(OperationKind::Merge));
    state.scm_stage_all_changes();
    settle(&mut state);
    state.scm_focus_field(ScmField::Message);
    state.handle_key(KeyInput::Text("mine".to_owned()));
    state.scm_primary_press();
    settle(&mut state);
    let now = git(&repo.0, &["rev-parse", "HEAD"]);
    assert_eq!(now.trim(), head, "a commit would have concluded the merge");
    state.scm_operation_is_mine();
    settle(&mut state);
    state.scm_operation_step(OperationStep::Continue);
    settle(&mut state);
    let parents = git(&repo.0, &["log", "-1", "--format=%P"]);
    assert!(parents.contains(&side), "the person's own merge goes on");

    plant(
        &repo.0,
        &[
            ("BISECT_START", "--force\n".to_owned()),
            ("BISECT_LOG", "git bisect start\n".to_owned()),
        ],
    );
    state.scm_refresh_now();
    settle(&mut state);
    assert_eq!(state.scm_operation(), Some(OperationKind::Bisect));
    for _ in 0..2 {
        state.scm_operation_step(OperationStep::Abort);
        if state.scm_depth().confirm().is_some() {
            state.scm_depth_confirm();
        }
        settle(&mut state);
        assert!(repo.0.join(".git/BISECT_START").exists());
        state.scm_operation_is_mine();
        settle(&mut state);
    }
    plant(&repo.0, &[("BISECT_START", "main\n".to_owned())]);
    state.scm_refresh_now();
    settle(&mut state);
    state.scm_operation_is_mine();
    settle(&mut state);
    state.scm_operation_step(OperationStep::Abort);
    state.scm_depth_confirm();
    settle(&mut state);
    assert!(
        !repo.0.join(".git/BISECT_START").exists(),
        "{:?}",
        state.scm.notice
    );
}

/// A repository whose own configuration has a filter that takes a secret out of a file before git
/// stores it, and puts it back into the file on the disk.
fn with_secret_filter(repo: &Path) {
    git(
        repo,
        &["config", "filter.strip.clean", "sed 's/hunter2/REMOVED/'"],
    );
    git(
        repo,
        &["config", "filter.strip.smudge", "sed 's/REMOVED/hunter2/'"],
    );
    write(repo, ".gitattributes", "*.env filter=strip\n");
    let lines: Vec<String> = (0..30).map(|n| format!("line {n}")).collect();
    write(repo, "app.env", &format!("{}\n", lines.join("\n")));
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "filter"]);
    let mut changed = lines;
    changed[2] = "password=hunter2".to_owned();
    changed[25] = "other".to_owned();
    write(repo, "app.env", &format!("{}\n", changed.join("\n")));
}

fn stored(repo: &Path) -> String {
    git(repo, &["show", ":app.env"])
}

/// Discarding, stashing and the like take a file back to what git stored, without what the filter
/// removed: git by itself does that. Nothing that is about more than this one file touches it.
#[test]
fn what_a_filter_removes_survives_actions_on_everything() {
    let _folders = ProcessFolders::hold();
    let (repo, data, mut state) = seeded();
    with_secret_filter(&repo.0);
    write(&repo.0, "dir/only.env", "kept\n");
    git(&repo.0, &["add", "-A"]);
    git(&repo.0, &["commit", "-qm", "another"]);
    // One file also has a change git would store, the other only what the filter removes.
    git(
        &repo.0,
        &["config", "filter.strip.clean", "sed '/hunter2/d'"],
    );
    git(&repo.0, &["config", "--unset", "filter.strip.smudge"]);
    let only = "kept\npassword=hunter2\n";
    let both = "password=hunter2\nother\n";
    let fill = || {
        write(&repo.0, "dir/only.env", only);
        write(&repo.0, "app.env", both);
        write(&repo.0, "a.txt", "changed\n");
        write(&repo.0, "new.txt", "new\n");
    };
    let whole = |what: &str| {
        let read = |name: &str| fs::read_to_string(repo.0.join(name)).expect("file");
        assert_eq!(read("dir/only.env"), only, "{what}");
        assert_eq!(read("app.env"), both, "{what}");
    };
    fill();
    open_panel(&mut state);
    let listed = |state: &State, path: &str| {
        let snapshot = state.scm_snapshot().expect("snapshot");
        snapshot.entries.iter().any(|entry| entry.path == path)
    };
    assert!(listed(&state, "app.env") && listed(&state, "a.txt"));
    // With a sandbox the filter tells that the other is not changed.
    if confined(&repo.0, &data.0.join("state"), "true") == Some(true) {
        assert!(!listed(&state, "dir/only.env"));
    }

    state.scm_request_discard_area(ScmArea::Changes);
    assert!(state.scm_discard_note().is_some(), "it says what stays");
    assert_eq!(state.scm_discard_opens(), None);
    state.scm_confirm();
    settle(&mut state);
    whole("discarding the section");
    assert_ne!(
        fs::read_to_string(repo.0.join("a.txt")).expect("a"),
        "changed\n"
    );

    fill();
    state.scm_refresh_now();
    settle(&mut state);
    state.scm_request_discard_dir(ScmArea::Changes, "dir");
    assert!(state.scm.confirm.is_none(), "nothing else is in there");

    for path in ["app.env", "a.txt"] {
        state.scm_select_toggle(ScmArea::Changes, path);
    }
    state.scm_bulk_request_discard();
    state.scm_depth_confirm();
    settle(&mut state);
    whole("discarding a selection");
    assert_ne!(
        fs::read_to_string(repo.0.join("a.txt")).expect("a"),
        "changed\n"
    );

    fill();
    state.scm_refresh_now();
    settle(&mut state);
    state.scm_stash_push();
    settle(&mut state);
    whole("a stash");
    assert!(!repo.0.join("new.txt").exists(), "{:?}", state.scm.notice);
    assert!(git(&repo.0, &["stash", "list"]).contains("stash@{0}"));

    // By itself it can be discarded, after a question that says what is lost.
    state.scm_refresh_now();
    settle(&mut state);
    state.scm_request_discard(ScmArea::Changes, "app.env");
    assert_eq!(state.scm_discard_opens(), Some("app.env"));
    assert!(state.scm_discard_note().is_some());
    state.scm_discard_open();
    assert!(state.scm.confirm.is_none());
    whole("opening it instead");
    state.scm_request_discard(ScmArea::Changes, "app.env");
    state.scm_confirm();
    settle(&mut state);
    let now = fs::read_to_string(repo.0.join("app.env")).expect("file");
    assert!(now != both && !now.contains("hunter2"), "{now}");
}

/// The panel reads without the filter, so it shows the secret. Nothing it offers may put what it
/// shows into the index, or what the index holds into the file.
#[test]
fn a_secret_a_filter_removes_never_reaches_the_index() {
    let _folders = ProcessFolders::hold();
    let (repo, _data, mut state) = seeded();
    with_secret_filter(&repo.0);
    open_panel(&mut state);
    let snapshot = state.scm_snapshot().expect("snapshot");
    let entry = snapshot
        .entries
        .iter()
        .find(|entry| entry.path == "app.env");
    let entry = entry.expect("changed").clone();
    assert!(state.scm_entry_note(&entry).is_some(), "the row says so");

    let read = |state: &mut State| {
        state.open_diff_for("app.env", None, DiffSource::Unstaged, None);
        wait_until(state, "the diff", |s| {
            s.scm
                .diff
                .as_ref()
                .is_some_and(|d| d.load != DiffLoad::Loading)
        });
    };
    read(&mut state);
    let diff = state.scm.diff.as_ref().expect("diff");
    assert!(
        diff.raw_patch().contains("hunter2"),
        "it shows the file as it is"
    );
    assert!(diff.unfiltered && !diff.hunk_actions_allowed());
    assert!(!diff.summary.is_empty(), "and says so");
    assert_eq!(diff.hunks.len(), 2);

    let on_disk = fs::read_to_string(repo.0.join("app.env")).expect("file");
    for hunk in 0..2 {
        state.diff_stage_hunk(hunk);
        settle(&mut state);
        state.diff_request_discard_hunk(hunk);
        state.discard_hunk(hunk);
        settle(&mut state);
        let now = fs::read_to_string(repo.0.join("app.env")).expect("file");
        assert_eq!(now, on_disk, "nothing was discarded");
        assert!(!stored(&repo.0).contains("hunter2") && !stored(&repo.0).contains("other"));
    }
    // A diff from before the filter was there.
    let forced = |state: &mut State| {
        let diff = state.scm.diff.as_mut().expect("diff");
        diff.unfiltered = false;
        diff.full_file = false;
        assert!(diff.hunk_actions_allowed());
    };
    forced(&mut state);
    state.diff_stage_hunk(0);
    settle(&mut state);
    assert!(!stored(&repo.0).contains("hunter2"));

    // The whole file goes through the filter, one by one, all together and in a commit.
    state.scm_stage("app.env");
    settle(&mut state);
    assert!(stored(&repo.0).contains("REMOVED") && !stored(&repo.0).contains("hunter2"));
    state.open_diff_for("app.env", None, DiffSource::Staged, None);
    settle(&mut state);
    wait_until(&mut state, "the diff", |s| {
        s.scm
            .diff
            .as_ref()
            .is_some_and(|d| d.load == DiffLoad::Ready)
    });
    let diff = state.scm.diff.as_ref().expect("diff");
    assert!(diff.hunk_actions_allowed(), "both sides were filtered");
    state.diff_unstage_hunk(1);
    settle(&mut state);
    assert!(stored(&repo.0).contains("REMOVED") && !stored(&repo.0).contains("other"));
    state.scm_stage_all_changes();
    settle(&mut state);
    state.scm_focus_field(ScmField::Message);
    state.handle_key(KeyInput::Text("mine".to_owned()));
    state.scm_primary_press();
    settle(&mut state);
    let committed = git(&repo.0, &["show", "HEAD:app.env"]);
    assert!(committed.contains("REMOVED") && committed.contains("other"));
    assert!(!committed.contains("hunter2"));
    assert!(
        fs::read_to_string(repo.0.join("app.env"))
            .expect("file")
            .contains("hunter2")
    );
}

/// Git waits for ever on a pipe in the place of a file. The panel names it at once, and reads
/// again when it is gone.
#[test]
fn a_pipe_as_configuration_does_not_stop_the_panel() {
    let _folders = ProcessFolders::hold();
    let (repo, data, mut state) = seeded();
    let data_dir = data.0.join("state");
    let plant = "git init -q sub; echo x > sub/f; git -C sub add f; \
                 git -C sub -c user.name=t -c user.email=t@t commit -qm a; \
                 printf '[submodule \"s\"]\\n\\tpath = sub\\n\\turl = ./sub\\n' > .gitmodules; \
                 git add sub .gitmodules; rm sub/.git/config; mkfifo sub/.git/config";
    if confined(&repo.0, &data_dir, plant) != Some(true) {
        return;
    }
    let started = Instant::now();
    state.set_inspector_tab(InspectorTab::SourceControl);
    wait_until_read(&mut state);
    let ScmLoad::Failed(said) = state.scm.load.clone() else {
        panic!("{:?}", state.scm.load);
    };
    assert!(said.contains("sub/.git/config"), "{said}");
    assert!(!said.contains("lumen-cannot-check"), "{said}");
    state.scm_stage("a.txt");
    wait_until_read(&mut state);
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "nothing waited on it"
    );
    fs::remove_dir_all(repo.0.join("sub")).expect("remove");
    state.scm_refresh_now();
    settle(&mut state);
    assert_eq!(state.scm.load, ScmLoad::Ready);
}

/// [`settle`] for a repository that cannot be read.
fn wait_until_read(state: &mut State) {
    let end = Instant::now() + Duration::from_secs(60);
    state.scm_refresh_now();
    loop {
        state.tick();
        if idle(state) {
            return;
        }
        assert!(Instant::now() < end, "the read does not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}
