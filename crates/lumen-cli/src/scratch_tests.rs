//! Every command that keeps running removes the temporary folders of processes that ended, and
//! leaves none of its own.

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use lumen_common::proc::login_env;
use lumen_common::testutil::{TestDir, wait_for};

/// The command line, one word per line, that a child process of these tests runs.
const LINE: &str = "LUMEN_TEST_LINE";
const ABANDONED: &str = "lumen-secret-0123456789ab";

/// Run `test` of this module again in a process that takes `line` from [`LINE`] and has a data
/// folder and the temporary folder `temp` of its own.
fn start(test: &str, line: &[&str], data: &Path, temp: &Path) -> Child {
    let module = module_path!()
        .split_once("::")
        .map_or("", |(_, module)| module);
    lumen_common::proc::command(std::env::current_exe().expect("test binary"))
        .args([&format!("{module}::{test}"), "--exact"])
        .env(LINE, line.join("\n"))
        .env("LUMEN_HOME", data)
        .env("TMPDIR", temp)
        .env("TEMP", temp)
        .env("TMP", temp)
        .current_dir(data)
        // Held open: the servers on standard input run until it ends.
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("run the test binary")
}

fn line_to_run() -> Option<Vec<String>> {
    let line = login_env::var_os(LINE)?;
    Some(line.to_str()?.lines().map(str::to_owned).collect())
}

/// What a killed process leaves: a folder and its lock file, which nobody holds.
fn abandon(temp: &Path) -> PathBuf {
    let dir = temp.join(ABANDONED);
    std::fs::create_dir_all(dir.join("0")).expect("folder");
    std::fs::write(dir.join("0/0"), "secret").expect("file");
    std::fs::write(temp.join(format!("{ABANDONED}.lock")), "").expect("lock file");
    dir
}

#[test]
fn commands_that_keep_running_remove_abandoned_folders() {
    const TEST: &str = "commands_that_keep_running_remove_abandoned_folders";
    if let Some(line) = line_to_run() {
        let _ = super::dispatch(&line);
        // A command that failed at once ends before its sweep; the parent ends this process.
        std::thread::sleep(lumen_common::testutil::CEILING);
        return;
    }
    let dir = TestDir::with_prefix("lumen-cli", "sweeps");
    let missing_server = ["mcp", "proxy", "--server", "none", "--root", "."];
    let lines: &[&[&str]] = &[
        &["serve", "--bind", "127.0.0.1:0"],
        &["companion", "--bind", "127.0.0.1:0", "--no-mdns"],
        #[cfg(feature = "ssh")]
        &["remote", "--bind", "127.0.0.1:0"],
        #[cfg(feature = "ssh")]
        &["remote", "--stdio"],
        &["orchestrate", "serve"],
        &["orchestrate", "mcp"],
        &["orchestrate", "wait"],
        &["mcp", "tools"],
        &missing_server,
        #[cfg(unix)]
        &["terminal-daemon", "run"],
    ];
    for (index, line) in lines.iter().enumerate() {
        let (data, temp) = (dir.join(format!("d{index}")), dir.join(format!("t{index}")));
        std::fs::create_dir_all(&data).expect("data folder");
        let abandoned = abandon(&temp);
        let mut child = start(TEST, line, &data, &temp);
        wait_for(&line.join(" "), || !abandoned.exists());
        child.kill().expect("end the command");
        child.wait().expect("wait");
    }
}

/// `lumen remote` has no normal way out: a signal ends it.
#[cfg(all(unix, feature = "ssh"))]
#[test]
fn a_stopped_remote_leaves_no_folder() {
    if let Some(line) = line_to_run() {
        let _held = lumen_core::scratch::ProcessFolders::hold();
        let own = lumen_core::scratch::Folder::Secret.path().expect("folder");
        std::fs::write(own.join("key"), "secret").expect("file");
        let _ = super::dispatch(&line);
        panic!("the signal ends the process");
    }
    let dir = TestDir::with_prefix("lumen-cli", "remote-end");
    let (data, temp) = (dir.join("data"), dir.join("temp"));
    std::fs::create_dir_all(&data).expect("data folder");
    let abandoned = abandon(&temp);
    // A port that was free a moment ago: the test must find the listener.
    let bind = {
        let free = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        format!("127.0.0.1:{}", free.local_addr().expect("address").port())
    };
    let mut child = start(
        "a_stopped_remote_leaves_no_folder",
        &["remote", "--bind", &bind],
        &data,
        &temp,
    );
    let secrets = || {
        let entries = std::fs::read_dir(&temp).expect("temporary folder");
        entries
            .flatten()
            .filter(|entry| {
                let name = entry.file_name();
                name.to_string_lossy().starts_with("lumen-secret-")
            })
            .count()
    };
    wait_for("the sweep", || !abandoned.exists());
    wait_for("the abandoned lock file", || secrets() == 2);
    // It listens only after its signal handlers are in place; before, the signal would kill it.
    wait_for("the listener", || {
        std::net::TcpStream::connect(&bind).is_ok()
    });
    let stopped = lumen_common::proc::command("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .expect("kill");
    assert!(stopped.success());
    let status = child.wait().expect("wait");
    assert_eq!(status.code(), Some(0));
    assert_eq!(secrets(), 0);
}
