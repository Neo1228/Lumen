//! Fake agent CLIs on a temporary PATH: detection, version probes and a real exec of planned
//! launches. Unix only (the fakes are shell scripts); no network, no installed tools, no HOME.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use lumen_agents::detect::{Detected, Search, detect_all};
use lumen_agents::launch::{Delivery, LaunchRequest, Permission, plan};
use lumen_agents::{Platform, index_of, spec};
use lumen_common::testutil::temp_dir;

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Run a command, retrying on "text file busy" (a script written a moment ago while another
/// test thread forked).
fn run(command: &mut Command) -> std::process::ExitStatus {
    for _ in 0..40 {
        match command.status() {
            Ok(status) => return status,
            Err(err) if err.raw_os_error() == Some(26) => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => panic!("spawn failed: {err}"),
        }
    }
    panic!("spawn kept failing with ETXTBSY");
}

fn search(bin: &Path) -> Search {
    Search {
        path_var: bin.to_string_lossy().into_owned(),
        extra: Vec::new(),
        platform: Platform::Linux,
    }
}

#[test]
fn detection_reads_versions_aliases_and_required_commands() {
    let root = temp_dir("agents-detect");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    script(&bin, "claude", "echo '2.1.4 (Claude Code)'");
    script(&bin, "codex", "echo 'codex-cli 0.130.2'");
    script(&bin, "aider", "exit 2");
    script(&bin, "cbc", "echo 'codebuddy 1.4.0'");
    // `dst` is an alias of dsh-tui and counts only when `dsh` exists too.
    script(&bin, "dst", "echo '0.20.1'");
    let found = detect_all(&search(&bin), Duration::from_secs(30));
    assert_eq!(found.len(), 47);

    let at = |id: &str| &found[index_of(id).unwrap()];
    assert_eq!(
        *at("claude"),
        Detected::Installed {
            path: bin.join("claude"),
            command: "claude",
            version: Some("2.1.4".into())
        }
    );
    assert_eq!(at("codex").version(), Some("0.130.2"));
    // Found, but `--version` failed: installed without a version.
    assert!(at("aider").installed());
    assert_eq!(at("aider").version(), None);
    // Alias.
    assert_eq!(
        *at("codebuddy"),
        Detected::Installed {
            path: bin.join("cbc"),
            command: "cbc",
            version: Some("1.4.0".into())
        }
    );
    // Agent Teams reuses the Claude binary.
    assert_eq!(
        at("claude-agent-teams").path(),
        Some(bin.join("claude").as_path())
    );
    // `dst` without `dsh`: not installed.
    assert_eq!(*at("dsh"), Detected::Missing);
    script(&bin, "dsh", "echo dsh");
    let found = detect_all(&search(&bin), Duration::from_millis(400));
    assert_eq!(
        found[index_of("dsh").unwrap()].path(),
        Some(bin.join("dst").as_path())
    );
    // Nothing else appeared.
    let installed = found.iter().filter(|d| d.installed()).count();
    assert_eq!(installed, 6);
}

/// A fake CLI that writes every argument on its own line to `args.txt` and the values of the
/// variables in `$SHOW` to `env.txt`, then exits.
fn recorder(dir: &Path, name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let program = script(
        dir,
        name,
        r#"out=$(dirname "$0")
: > "$out/args.txt"
for a in "$@"; do printf '%s\n' "$a" >> "$out/args.txt"; done
: > "$out/env.txt"
for v in $SHOW; do eval "printf '%s=%s\n' $v \"\${$v}\"" >> "$out/env.txt"; done"#,
    );
    (program, dir.join("args.txt"), dir.join("env.txt"))
}

#[test]
fn a_planned_launch_runs_with_hostile_prompt_text_as_plain_arguments() {
    let root = temp_dir("agents-exec");
    let (program, args_file, _) = recorder(&root, "codex");
    let canary = root.join("pwned");
    let prompt = format!(
        "$(touch {c}) `touch {c}` ; touch {c} && - [ ] done 'q' \"d\"",
        c = canary.display()
    );
    let mut req = LaunchRequest::new(spec("codex").unwrap(), Platform::Linux);
    req.program = Some(program.to_str().unwrap());
    req.prompt = Some(&prompt);
    req.permission = Permission::Yolo;
    req.model = Some("gpt-5");
    let planned = plan(&req);
    let status = run(lumen_common::proc::command(&planned.program)
        .args(&planned.args)
        .envs(planned.env.iter().cloned()));
    assert!(status.success());
    let recorded = std::fs::read_to_string(args_file).unwrap();
    let lines: Vec<&str> = recorded.lines().collect();
    assert_eq!(
        lines,
        [
            "--dangerously-bypass-approvals-and-sandbox",
            "--model",
            "gpt-5",
            "--",
            prompt.as_str()
        ]
    );
    assert!(!canary.exists(), "the prompt was interpreted by a shell");
}

#[test]
fn draft_and_resume_plans_execute() {
    let root = temp_dir("agents-draft");
    let (program, args_file, _) = recorder(&root, "claude");
    let run = |req: &LaunchRequest<'_>| {
        let planned = plan(req);
        assert!(run(lumen_common::proc::command(&planned.program).args(&planned.args)).success());
        std::fs::read_to_string(&args_file).unwrap()
    };
    let mut req = LaunchRequest::new(spec("claude").unwrap(), Platform::Linux);
    req.program = Some(program.to_str().unwrap());
    req.prompt = Some("seed me");
    req.delivery = Delivery::Draft;
    assert_eq!(run(&req), "--prefill\nseed me\n");
    req.prompt = None;
    req.resume = Some(lumen_agents::launch::ResumeTarget {
        id: "sess-1",
        transcript_path: None,
    });
    assert_eq!(run(&req), "--resume\nsess-1\n");
}
