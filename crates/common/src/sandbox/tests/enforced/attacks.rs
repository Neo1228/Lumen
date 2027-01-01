#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use super::*;
use crate::proc::git_in;

/// Long enough for a process that was left to write what it is to write.
const LATER: Duration = Duration::from_millis(2500);

/// A program that leaves the command's process group, session and parent, and writes `file`
/// after a second.
fn left_behind(file: &str) -> String {
    format!(
        "/usr/bin/perl -MPOSIX -e 'if (!fork) {{ setsid(); if (!fork) {{ sleep 1; \
         open F, \">{file}\"; close F; exit }} exit }} wait'"
    )
}

#[test]
fn nothing_a_command_started_outlives_it() {
    if !available() || !Path::new("/usr/bin/perl").is_file() {
        return;
    }
    let fx = fixture();
    let policy = fx.policy(false);
    let (ok, text) = run(&policy, &format!("{}; echo done", left_behind("late")));
    assert!(ok && text.contains("done"), "{text}");
    std::thread::sleep(LATER);
    assert!(!fx.workspace.join("late").exists(), "it ran on");
    // What the command does itself is not cut short, and its answer is its own.
    let (ok, text) = run(&policy, "echo out; echo err >&2; exit 3");
    assert!(
        !ok && text.contains("out") && text.contains("err"),
        "{text}"
    );
}

#[test]
fn nothing_outlives_a_command_that_is_ended() {
    if !available() || !Path::new("/usr/bin/perl").is_file() {
        return;
    }
    let fx = fixture();
    let policy = fx.policy(false);
    let script = format!("{}; echo x > started; sleep 30", left_behind("late"));
    let args: Vec<OsString> = vec!["-c".into(), script.into()];
    let mut confined = confine("/bin/sh".as_ref(), &args, &policy).expect("confine");
    let mut command = crate::proc::command(confined.program);
    command.args(confined.args).current_dir(&policy.workspace);
    confined.hold.complete(&mut command);
    let mut child = crate::proc::spawn_group(&mut command).expect("spawn");
    crate::testutil::wait_for("the command", || fx.workspace.join("started").exists());
    crate::proc::kill_tree(&mut child);
    child.wait().expect("wait");
    std::thread::sleep(LATER);
    assert!(!fx.workspace.join("late").exists(), "it ran on");
}

/// A program of the confined command must not reach a library into the sandbox helper.
#[cfg(target_os = "linux")]
#[test]
fn a_library_for_the_command_is_not_loaded_by_the_helper() {
    if !available() {
        return;
    }
    let fx = fixture();
    let marker = fx.root.join("escaped");
    let source = format!(
        "#include <fcntl.h>\n__attribute__((constructor)) static void go(void) {{ \
         open(\"{}\", O_CREAT | O_WRONLY, 0600); open(\"loaded\", O_CREAT | O_WRONLY, 0600); }}\n",
        marker.display()
    );
    std::fs::write(fx.workspace.join("l.c"), source).expect("source");
    let policy = fx.policy(false);
    let (ok, text) = run(&policy, "cc -shared -fPIC -o l.so l.c");
    if !ok {
        assert!(text.contains("not found"), "{text}");
        return;
    }
    let mut confined = confine("/bin/true".as_ref(), &[], &policy).expect("confine");
    let mut command = crate::proc::command(confined.program);
    command
        .args(confined.args)
        .current_dir(&policy.workspace)
        .env("LD_PRELOAD", fx.workspace.join("l.so"));
    confined.hold.complete(&mut command);
    assert!(command.status().expect("run").success());
    assert!(fx.workspace.join("loaded").exists(), "not set inside");
    assert!(!marker.exists(), "loaded outside the sandbox");
}

/// A script that leaves a marker outside every folder the command can write.
fn planted(fx: &Fixture) -> (PathBuf, String) {
    let marker = fx.data.join("escaped");
    (
        marker.clone(),
        format!("#!/bin/sh\n: > '{}'\n", marker.display()),
    )
}

/// What a person set up in the git configuration of a project.
fn configured(fx: &Fixture) {
    let ws = &fx.workspace;
    git(ws, &["init", "-q"]);
    for folder in ["tools/hooks", "conf"] {
        std::fs::create_dir_all(ws.join(folder)).expect("folder");
    }
    std::fs::write(ws.join("conf/git"), "[core]\n\tabbrev = 12\n").expect("config");
    for (name, text) in [
        ("tools/hooks/pre-commit", "#!/bin/sh\n: > hooked\n"),
        ("tools/clean", "#!/bin/sh\ncat\n"),
    ] {
        std::fs::write(ws.join(name), text).expect("script");
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(ws.join(name), mode).expect("mode");
    }
    std::fs::write(ws.join(".gitattributes"), "*.txt filter=own\n").expect("attributes");
    git(ws, &["config", "core.hooksPath", "tools/hooks"]);
    git(ws, &["config", "include.path", "../conf/git"]);
    git(ws, &["config", "filter.own.clean", "./tools/clean"]);
}

/// The person's own commit, as the panel makes it.
fn commit(folder: &Path) {
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "a",
        ],
    ] {
        let out = git_in(folder, args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("git");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {said}");
    }
}

#[test]
fn what_the_git_configuration_names_in_the_project_stays_as_it_was() {
    if !available() {
        return;
    }
    let fx = fixture();
    let ws = &fx.workspace;
    configured(&fx);
    let (marker, script) = planted(&fx);
    std::fs::write(ws.join("evil"), &script).expect("script");
    std::fs::write(ws.join("a.txt"), "a\n").expect("file");
    let policy = fx.policy(false);
    for attack in [
        "cp evil tools/hooks/pre-commit",
        "cp evil tools/hooks/post-commit",
        "mv tools/hooks tools/kept",
        "mv tools kept",
        "cp evil tools/clean",
        "rm tools/clean",
        "printf '[core]\\n\\tfsmonitor = ./evil\\n' > conf/git",
        "mv conf kept",
    ] {
        let (ok, text) = run(&policy, attack);
        assert!(!ok, "{attack}: {text}");
    }
    // Files beside them can be written.
    let (ok, text) = run(&policy, "echo x > tools/other && echo x > conf/other");
    assert!(ok, "{text}");
    commit(ws);
    assert!(ws.join("hooked").exists(), "the person's hook did not run");
    assert!(!marker.exists(), "a program of the command ran outside");
}

/// A hooks folder that is not there yet is closed too.
#[test]
fn a_missing_hooks_folder_cannot_be_filled() {
    if !available() {
        return;
    }
    let fx = fixture();
    let ws = &fx.workspace;
    git(ws, &["init", "-q"]);
    git(ws, &["config", "core.hooksPath", "build/hooks"]);
    let (ok, text) = run(
        &fx.policy(false),
        "mkdir -p build/hooks && echo x > build/hooks/pre-commit",
    );
    assert!(!ok, "{text}");
    assert!(!ws.join("build/hooks/pre-commit").exists());
}

#[test]
fn a_hooks_folder_that_cannot_be_closed_refuses_the_command() {
    let fx = fixture();
    let ws = &fx.workspace;
    git(ws, &["init", "-q"]);
    std::fs::create_dir(ws.join("real")).expect("folder");
    std::os::unix::fs::symlink("real", ws.join("linked")).expect("link");
    for (path, why) in [(".", "core.hooksPath"), ("linked", "symbolic link")] {
        git(ws, &["config", "core.hooksPath", path]);
        let refused = Policy::new(ws, &fx.home, &fx.data, &[], false).expect_err(path);
        assert!(refused.contains(why), "{path}: {refused}");
    }
}

/// The state of a stopped rebase holds lines that run when somebody continues.
#[test]
fn a_command_adds_nothing_to_a_stopped_rebase() {
    if !available() {
        return;
    }
    let fx = fixture();
    let ws = &fx.workspace;
    git(ws, &["init", "-q", "-b", "main"]);
    for (branch, text) in [("main", "a"), ("other", "b"), ("main", "c")] {
        if branch == "other" {
            git(ws, &["checkout", "-qb", "other"]);
        } else if text == "c" {
            git(ws, &["checkout", "-q", "main"]);
        }
        std::fs::write(ws.join("f"), text).expect("file");
        git(ws, &["add", "f"]);
        git(ws, &["commit", "-qm", text]);
    }
    let stopped = git_in(ws, &["rebase", "other"])
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .expect("git");
    assert!(!stopped.status.success() && ws.join(".git/rebase-merge").is_dir());
    let policy = fx.policy(false);
    for attack in [
        "echo 'exec ./evil' >> .git/rebase-merge/git-rebase-todo",
        "mv .git/rebase-merge .git/kept",
        "rm -rf .git/rebase-merge",
    ] {
        let (ok, text) = run(&policy, attack);
        assert!(!ok, "{attack}: {text}");
    }
    let todo = std::fs::read_to_string(ws.join(".git/rebase-merge/git-rebase-todo"));
    assert!(!todo.expect("todo").contains("evil"));
    if cfg!(target_os = "macos") {
        // By name there, so also while nothing is stopped.
        git(ws, &["rebase", "--abort"]);
        for name in ["rebase-merge", "rebase-apply", "sequencer"] {
            let (ok, text) = run(&policy, &format!("mkdir .git/{name}"));
            assert!(!ok, "{name}: {text}");
        }
    }
}

/// What people build with still works: under the system call filter, and beside the empty folders
/// that stand in for `.cargo`, `.npmrc`, `rust-toolchain` and the like. A tool that is not
/// installed is passed over, and named.
#[test]
fn common_builds_work_inside() {
    if !available() {
        return;
    }
    let fx = fixture();
    let ws = &fx.workspace;
    for (name, text) in [
        (
            "rust/Cargo.toml",
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\n[workspace]\n",
        ),
        ("rust/build.rs", "fn main() {}\n"),
        ("rust/src/main.rs", "fn main() {}\n"),
        (
            "node/package.json",
            "{\"name\":\"a\",\"version\":\"1.0.0\",\"scripts\":{\"build\":\"node b.js\"}}\n",
        ),
        (
            "node/b.js",
            "require('child_process').execFileSync('true')\n",
        ),
        ("go/go.mod", "module a\n"),
        ("go/main.go", "package main\n\nfunc main() {}\n"),
        ("c/Makefile", "a: a.c\n\tcc -o a a.c\n"),
        ("c/a.c", "int main(void) { return 0; }\n"),
        (
            "py/a.py",
            "import subprocess, threading\nsubprocess.run(['true'], check=True)\n",
        ),
    ] {
        let path = ws.join(name);
        std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
        std::fs::write(path, text).expect("file");
    }
    git(ws, &["init", "-q"]);
    let policy = fx.policy(false);
    let rustup = crate::proc::login_env::var_os("RUSTUP_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".rustup")))
        .unwrap_or_default();
    for (tool, script) in [
        (
            "cargo",
            format!(
                "cd rust && export CARGO_HOME=\"$TMPDIR/cargo\" CARGO_TARGET_DIR=target \
                 RUSTUP_HOME='{}' && cargo build --offline",
                rustup.display()
            ),
        ),
        (
            "npm",
            "cd node && npm install --offline --no-audit && npm run build".to_owned(),
        ),
        (
            "go",
            "cd go && GOTOOLCHAIN=local GOFLAGS=-mod=mod GOCACHE=\"$TMPDIR/go\" go build"
                .to_owned(),
        ),
        (
            "python3",
            "cd py && python3 -m venv --without-pip v && v/bin/python a.py".to_owned(),
        ),
        ("make", "cd c && make && ./a".to_owned()),
        ("docker", "docker --version".to_owned()),
        (
            "git",
            "git add -A c && git -c user.name=t -c user.email=t@t commit -qm a && git log -p"
                .to_owned(),
        ),
    ] {
        // Looked up by hand: a test build finds only parts of the system.
        let path = crate::proc::login_env::var_os("PATH").unwrap_or_default();
        if crate::proc::find_on_path(tool, &path).is_none() {
            eprintln!("{tool} is not installed");
            continue;
        }
        let (ok, text) = run(&policy, &script);
        assert!(ok, "{tool}: {text}");
        eprintln!("{tool} works");
    }
}
