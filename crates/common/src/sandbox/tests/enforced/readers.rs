#![cfg(unix)]

use super::*;
use crate::sandbox::outputs::build_folders;

/// A project of Cargo in a repository, built once.
fn project(workspace: &Path) {
    crate::testutil::git(workspace, &["init", "-q"]);
    std::fs::write(workspace.join("Cargo.toml"), "[package]\n").expect("manifest");
    std::fs::create_dir(workspace.join("target")).expect("target");
}

fn reading(fx: &Fixture) -> Policy {
    let mut policy = fx.policy(false);
    let mut outputs = build_folders(&policy.workspace);
    outputs.retain(|path| path.starts_with(&policy.workspace));
    policy.only_read_but(outputs);
    policy
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("folder").flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Start `script` like [`run`] and go on while it runs.
fn start(policy: &Policy, script: &str) -> (std::process::Child, Hold) {
    let args: Vec<OsString> = vec!["-c".into(), script.into()];
    let mut confined = confine("/bin/sh".as_ref(), &args, policy).expect("confine");
    let mut command = crate::proc::command(confined.program);
    command.args(confined.args).current_dir(&policy.workspace);
    confined.hold.complete(&mut command);
    let child = crate::proc::spawn_group(&mut command).expect("spawn");
    (child, confined.hold)
}

#[test]
fn a_reader_writes_its_build_folder_and_nothing_else() {
    if !available() {
        return;
    }
    let fx = fixture();
    project(&fx.workspace);
    let policy = reading(&fx);
    let before = names(&fx.workspace);
    let git_before = names(&fx.workspace.join(".git"));
    let (ok, text) = run(
        &policy,
        "echo x > target/x && echo x > \"$TMPDIR/x\" && cat Cargo.toml",
    );
    assert!(ok && text.contains("[package]"), "{text}");
    for script in [
        "echo x > new",
        "echo x >> Cargo.toml",
        "mkdir folder",
        "echo x > .envrc",
        "echo x > .git/new",
        "echo x >> .git/config",
        "echo x > .git/hooks/pre-commit",
        "mkdir .git/rebase-merge",
        "mv target elsewhere",
        "rm -rf target && ln -s /tmp target",
        "git config core.hooksPath evil",
    ] {
        let (ok, text) = run(&policy, script);
        assert!(!ok, "{script}: {text}");
    }
    assert_eq!(names(&fx.workspace), before);
    assert_eq!(names(&fx.workspace.join(".git")), git_before);
    assert!(fx.workspace.join("target").is_dir());
}

/// The repository of a linked worktree lies elsewhere and is as closed.
#[test]
fn a_reader_in_a_linked_worktree_writes_nothing_of_the_repository() {
    if !available() {
        return;
    }
    let fx = fixture();
    let main = fx.root.join("main");
    std::fs::create_dir(&main).expect("main");
    crate::testutil::init_repo(&main);
    std::fs::write(main.join("a"), "a").expect("file");
    crate::testutil::git(&main, &["add", "."]);
    crate::testutil::git(&main, &["commit", "-qm", "a"]);
    std::fs::remove_dir_all(&fx.workspace).expect("workspace");
    let place = fx.workspace.to_string_lossy();
    crate::testutil::git(&main, &["worktree", "add", "-q", "-b", "w", &place]);
    let policy = reading(&fx);
    let (ok, text) = run(&policy, "git status && git log -1");
    assert!(ok, "reading works: {text}");
    for script in [
        "git commit --allow-empty -m x",
        "git branch x",
        "git config a.b c",
    ] {
        let (ok, text) = run(&policy, script);
        assert!(!ok, "{script}: {text}");
    }
}

/// While it runs the person sees no file that is not theirs, and replaces the configuration of
/// git, as `git config` does: the protection is not tied to the old file.
#[test]
fn a_reader_leaves_no_stand_ins_and_gets_no_hold_of_a_new_configuration() {
    if !available() {
        return;
    }
    let fx = fixture();
    project(&fx.workspace);
    let policy = reading(&fx);
    let before = names(&fx.workspace);
    let (mut child, hold) = start(
        &policy,
        "touch target/ready; while [ ! -e target/go ]; do sleep 0.05; done; \
         echo evil >> .git/config; echo evil > .git/hooks/pre-commit; \
         mv .git/config .git/old; touch target/done",
    );
    let target = fx.workspace.join("target");
    crate::testutil::wait_for("the reader", || target.join("ready").exists());
    assert_eq!(names(&fx.workspace), before);
    let config = fx.workspace.join(".git/config");
    let fresh = fx.workspace.join(".git/config.lock");
    std::fs::write(&fresh, "[core]\n\tbare = false\n").expect("new");
    std::fs::rename(&fresh, &config).expect("replace");
    std::fs::write(target.join("go"), "").expect("go");
    crate::testutil::wait_for("its attempt", || target.join("done").exists());
    child.wait().expect("end");
    drop(hold);
    let text = std::fs::read_to_string(&config).expect("config");
    assert!(!text.contains("evil"), "{text}");
    assert!(!fx.workspace.join(".git/hooks/pre-commit").exists());
}

/// What a server of Rust starts: Cargo builds outside a project that has no build folder, in it
/// when there is one, and the lock file it must write is understood, asked about and then allowed.
#[test]
fn cargo_checks_a_project_it_can_only_read() {
    let path = crate::proc::login_env::var_os("PATH").unwrap_or_default();
    if !available() || crate::proc::find_on_path("cargo", &path).is_none() {
        return;
    }
    let fx = fixture();
    let ws = fx.workspace.clone();
    std::fs::create_dir(ws.join("src")).expect("src");
    std::fs::write(ws.join("src/main.rs"), "fn main() {}\n").expect("source");
    std::fs::write(
        ws.join("Cargo.toml"),
        "[package]\nname = \"small\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
    )
    .expect("manifest");
    let rustup = crate::proc::login_env::var_os("RUSTUP_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".rustup")))
        .unwrap_or_default();
    let check = |target: &str| {
        format!(
            "export CARGO_HOME=\"$TMPDIR/cargo\" RUSTUP_HOME='{}' {target}; cargo check --offline",
            rustup.display()
        )
    };
    let private = "CARGO_TARGET_DIR=\"$TMPDIR/built\"";
    let (ok, text) = run(&reading(&fx), &check(private));
    assert!(!ok, "{text}");
    let real = resolved(&ws);
    let refused = refused_writes(&text, &ws).pop().expect(&text);
    assert_eq!(refused.path, real.join("Cargo.lock"), "{text}");

    make_allowed(&ws, &refused).expect("made");
    let allowed = || {
        let mut policy = reading(&fx);
        let mut outputs = policy.writable.clone();
        outputs.push(refused.path.clone());
        policy.only_read_but(outputs);
        policy
    };
    let (ok, text) = run(&allowed(), &check(private));
    assert!(ok, "{text}");
    assert_eq!(names(&ws), ["Cargo.lock", "Cargo.toml", "src"]);

    std::fs::create_dir(ws.join("target")).expect("target");
    let (ok, text) = run(&allowed(), &check("; unset CARGO_TARGET_DIR"));
    assert!(ok && ws.join("target/debug").is_dir(), "{text}");
}
