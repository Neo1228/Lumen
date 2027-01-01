#![allow(clippy::expect_used, reason = "test assertions")]

use lumen_common::testutil::{TestDir, git, init_repo};

use super::*;

fn plant(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
        std::fs::write(path, text).expect("file");
    }
}

/// Every option that could name a program, or that nobody knows, is a problem; those git writes
/// for an ordinary rebase or pick are none.
#[test]
fn only_what_is_known_to_start_no_program_passes() {
    let harmless: [&[(&str, &str)]; 6] = [
        &[
            (
                "rebase-merge/git-rebase-todo",
                "pick 1234 exec a\nfixup -C 12ab b\n# exec no\nmerge -C 12ab side\nupdate-ref refs/heads/x\n",
            ),
            ("rebase-merge/strategy", "ort\n"),
            (
                "rebase-merge/strategy_opts",
                " '--ours' --find-renames=50%\n",
            ),
            ("rebase-merge/gpg_sign_opt", "-S0123ABCD\n"),
            ("rebase-merge/orig-head", "0123456789abcdef\n"),
            ("rebase-merge/head-name", "refs/heads/topic\n"),
        ],
        &[
            ("rebase-apply/apply-opt", " '-C3' --whitespace=fix\n"),
            ("rebase-apply/orig-head", "0123456789abcdef\n"),
            ("rebase-apply/0001", "a patch\n"),
            ("rebase-apply/next", "1\n"),
        ],
        &[
            ("sequencer/todo", "pick 1234 a\npick 2345 b\n"),
            (
                "sequencer/opts",
                "[options]\n\tsignoff = true\n\tmainline = 1\n\tstrategy = ort\n\tstrategy-option = theirs\n",
            ),
        ],
        &[("REVERT_HEAD", "1234\n")],
        &[("MERGE_HEAD", "1234\n")],
        &[("BISECT_START", "feature/a\n")],
    ];
    for files in harmless {
        let dir = TestDir::with_prefix("lumen-operation", "harmless");
        plant(&dir.join("git"), files);
        let found = operation_in(&dir.join("git"), "", &dir.join("data")).expect("found");
        assert_eq!(found.problem, None, "{files:?}");
    }
    for (name, text) in [
        ("rebase-merge/git-rebase-todo", "exec ./evil\n"),
        ("rebase-merge/git-rebase-todo", "pick 12ab a\n  x ./evil\n"),
        ("rebase-merge/git-rebase-todo", "unheard-of 12ab\n"),
        ("rebase-merge/strategy", "x/evil\n"),
        ("rebase-merge/strategy", "octopus; evil\n"),
        ("rebase-merge/strategy_opts", "--exec=evil\n"),
        ("rebase-merge/gpg_sign_opt", "-S--evil\n"),
        ("rebase-merge/head-name", "refs/remotes/x\n"),
        ("rebase-merge/onto", "--evil\n"),
        ("rebase-apply/apply-opt", "--directory=../..\n"),
        ("rebase-apply/apply-opt", "--unsafe-paths\n"),
        ("sequencer/todo", "exec evil\n"),
        ("sequencer/opts", "[options]\n\tstrategy = x/evil\n"),
        ("sequencer/opts", "[options] strategy = x/evil\n"),
        ("sequencer/opts", "[include]\n\tpath = evil\n"),
        ("sequencer/opts", "[options]\n\tstrategy = or\\\nt\n"),
        ("sequencer/opts", "[options]\n\tunheard-of = 1\n"),
        ("BISECT_START", "--evil\n"),
        // Git before 2.34 runs a script when it finds this folder.
        ("rebase-merge/rewritten/x", "1234\n"),
        ("rebase-merge/unheard-of", ""),
        ("rebase-apply/unheard-of", ""),
        ("sequencer/unheard-of", ""),
    ] {
        let dir = TestDir::with_prefix("lumen-operation", "harmful");
        // Also when the panel names another operation.
        plant(&dir.join("git"), &[("MERGE_HEAD", "1234\n"), (name, text)]);
        let found = operation_in(&dir.join("git"), "", &dir.join("data")).expect("found");
        assert!(found.problem.is_some(), "{name}: {text}");
    }
}

#[cfg(unix)]
#[test]
fn links_and_pipes_are_not_read() {
    let dir = TestDir::with_prefix("lumen-operation", "links");
    let (own, other) = (dir.join("git"), dir.join("other"));
    plant(
        &other,
        &[("git-rebase-todo", "pick 1234 a\n"), ("todo", "")],
    );
    std::fs::create_dir_all(&own).expect("folder");
    std::os::unix::fs::symlink(&other, own.join("rebase-merge")).expect("link");
    let found = operation_in(&own, "", &dir.join("data")).expect("found");
    assert!(found.problem.is_some(), "a folder that is a link");
    std::fs::remove_file(own.join("rebase-merge")).expect("unlink");
    std::fs::create_dir(own.join("rebase-merge")).expect("folder");
    let pipe = own.join("rebase-merge/strategy");
    let made = lumen_common::proc::command("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo").success());
    let found = operation_in(&own, "", &dir.join("data")).expect("found");
    assert!(found.problem.is_some(), "a pipe, without waiting on it");
}

/// What Lumen starts it may go on with. Once that is over, files of the same kind are not Lumen's.
#[test]
fn the_record_covers_one_operation_from_its_start_to_its_end() {
    let dir = TestDir::with_prefix("lumen-operation", "record").canonical();
    let (repo, data) = (dir.join("repo"), dir.join("data"));
    std::fs::create_dir(&repo).expect("folder");
    init_repo(&repo);
    let save = |text: &str| {
        std::fs::write(repo.join("a"), text).expect("file");
        git(&repo, &["add", "a"]);
        git(&repo, &["commit", "-qm", "a"]);
    };
    save("one\n");
    git(&repo, &["checkout", "-q", "-b", "side"]);
    save("side\n");
    git(&repo, &["checkout", "-q", "-"]);
    save("main\n");
    let run = |args: &[&str]| {
        let started = before(&repo, args, &data)?;
        let ran = git_text(&repo, args, LOOKUP);
        after(&repo, args, &data, &started);
        ran
    };
    let now = || {
        let (git_dir, head) = git_dir_and_head(&repo).expect("repository");
        operation_in(&git_dir, &head, &data)
    };
    for (start, end) in [
        (["merge", "side"], ["merge", "--abort"]),
        (["cherry-pick", "side"], ["cherry-pick", "--abort"]),
        (["rebase", "side"], ["rebase", "--abort"]),
    ] {
        assert!(run(&start).is_err(), "{start:?} stops at the conflict");
        let found = now().expect("unfinished");
        assert!(!found.unknown && found.problem.is_none(), "{found:?}");
        assert!(run(&end).is_ok(), "{end:?}");
        assert_eq!(now(), None);

        // The same again, by somebody else.
        let _ = git_text(&repo, &start, LOOKUP);
        let found = now().expect("unfinished");
        assert!(found.unknown, "{start:?} was not started here");
        assert!(run(&end).is_err(), "{end:?} waits for the person");
        assert!(now().is_some());
        let mut other = found.clone();
        other.contents.push("else".to_owned());
        assert!(confirm(&repo, &other, &data).is_err(), "not what was shown");
        confirm(&repo, &found, &data).expect("confirmed");
        assert!(run(&end).is_ok(), "{end:?}");
    }
}

/// The folders of operations git itself stopped in hold no name Lumen does not know.
#[test]
fn what_git_itself_writes_is_known() {
    for args in [
        &["rebase", "--merge", "main"][..],
        &["rebase", "--apply", "main"],
        &[
            "rebase",
            "--merge",
            "--autosquash",
            "-i",
            "--update-refs",
            "--signoff",
            "main",
        ],
        &["cherry-pick", "main~1", "main"],
    ] {
        let dir = TestDir::with_prefix("lumen-operation", "real").canonical();
        let repo = dir.join("repo");
        std::fs::create_dir(&repo).expect("folder");
        init_repo(&repo);
        let save = |text: &str| {
            std::fs::write(repo.join("a"), text).expect("file");
            git(&repo, &["add", "a"]);
            git(&repo, &["commit", "-qm", text]);
        };
        save("one");
        git(&repo, &["checkout", "-q", "-b", "side"]);
        save("side");
        save("side more");
        git(&repo, &["checkout", "-q", "main"]);
        save("main");
        save("main more");
        git(&repo, &["checkout", "-q", "side"]);
        let stopped = lumen_common::proc::git_command()
            .args(["-c", "sequence.editor=true", "-c", "core.editor=true"])
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(&repo)
            .output()
            .expect("git");
        assert!(!stopped.status.success(), "{args:?} went through");
        let found = operation_in(&repo.join(".git"), "", &dir.join("data")).expect("stopped");
        assert_eq!(found.problem, None, "{args:?}");
    }
}
