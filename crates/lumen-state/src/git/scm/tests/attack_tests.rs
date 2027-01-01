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
        assert_eq!(state.scm_operation(), Some(OperationKind::Rebase));
    }
}
