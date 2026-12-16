#![allow(clippy::unwrap_used)]
use hearth_core::{MAX_RECEIPT_BYTES, MAX_TEXT_BYTES};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::{Command, Output, Stdio},
    sync::{Arc, Barrier},
    thread,
};
use tempfile::tempdir;

fn cmd(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hearth"));
    c.current_dir(root).args(args);
    c
}

fn execute(root: &Path, args: &[&str], input: &[u8], expected: i32) -> Output {
    let mut child = cmd(root, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(
        result.status.code(),
        Some(expected),
        "{args:?} stderr={}",
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

fn read(root: &Path, args: &[&str], input: &[u8], expected: i32) -> Value {
    serde_json::from_slice(&execute(root, args, input, expected).stdout).unwrap()
}

fn setup(root: &Path) -> Value {
    read(root, &["init", "store"], b"", 0);
    read(
        root,
        &["propose", "store", "report.txt"],
        "일정 확인\t12월\n".as_bytes(),
        0,
    )
}

#[test]
fn review_one_output_and_distinguish_history_from_live_bytes() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let p = setup(root);
    assert_eq!(p["content"], "일정 확인\t12월\n");
    assert_eq!(p["proposal"]["target"], "report.txt");
    let id = p["run_id"].as_str().unwrap();
    let digest = p["proposal_digest"].as_str().unwrap();
    assert_eq!(read(root, &["show", "store", id], b"", 0), p);
    execute(root, &["approve", "store", id, "wrong"], b"", 3);
    execute(root, &["apply", "store", id], b"", 3);
    assert_eq!(
        read(root, &["verify", "store", id], b"", 4)["verdict"],
        "unverified"
    );
    read(root, &["approve", "store", id, digest], b"", 0);
    let applied = read(root, &["apply", "store", id], b"", 0);
    assert_eq!(applied["state"], "verified");
    let dest = root.join("store/stage/report.txt");
    assert_eq!(fs::read_to_string(&dest).unwrap(), "일정 확인\t12월\n");
    assert_eq!(
        read(root, &["verify", "store", id], b"", 0)["verdict"],
        "verified"
    );
    execute(root, &["apply", "store", id], b"", 3);
    execute(root, &["recover", "store", id], b"", 3);
    let raw = execute(root, &["export", "store", id], b"", 0).stdout;
    assert!(!String::from_utf8_lossy(&raw).contains("일정 확인"));
    let tip = applied["tip"].as_str().unwrap();
    assert_eq!(
        read(root, &["check", tip], &raw, 0)["scope"],
        "metadata_only"
    );
    execute(root, &["check", "wrong"], &raw, 2);
    fs::write(dest, "일정 확인\t11월\n").unwrap();
    let live = read(root, &["verify", "store", id], b"", 4);
    assert_eq!(live["state"], "verified");
    assert_eq!(live["verdict"], "refuted");
    assert_eq!(live["reason"], "digest");
    assert_eq!(execute(root, &["export", "store", id], b"", 0).stdout, raw);
}

#[test]
fn rejection_and_collision_do_not_create_permission() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let p = setup(root);
    let id = p["run_id"].as_str().unwrap();
    read(
        root,
        &[
            "reject",
            "store",
            id,
            p["proposal_digest"].as_str().unwrap(),
        ],
        b"",
        0,
    );
    execute(root, &["apply", "store", id], b"", 3);
    let another = read(root, &["propose", "store", "report.txt"], b"new", 0);
    let id = another["run_id"].as_str().unwrap();
    read(
        root,
        &[
            "approve",
            "store",
            id,
            another["proposal_digest"].as_str().unwrap(),
        ],
        b"",
        0,
    );
    let existing = root.join("store/stage/report.txt");
    fs::write(&existing, b"keep").unwrap();
    assert_eq!(
        read(root, &["apply", "store", id], b"", 3)["state"],
        "conflict"
    );
    assert_eq!(fs::read(existing).unwrap(), b"keep");
    assert_eq!(read(root, &["list", "store"], b"", 0)[0]["run_id"], id);
}

#[test]
fn input_caps_and_control_characters_do_not_leak_to_terminal() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    read(root, &["init", "store"], b"", 0);
    execute(root, &["init", "store"], b"", 1);
    for text in [
        "\u{202e}x".as_bytes(),
        b"\x1b[2J",
        b" \t\n",
        b"x\r\n",
        &vec![b'y'; MAX_TEXT_BYTES + 1],
    ] {
        let out = execute(root, &["propose", "store", "report.txt"], text, 2);
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.contains(&0x1b));
    }
    let bad = execute(root, &["--\x1b[2J"], b"", 2);
    assert!(!bad.stderr.contains(&0x1b));
    execute(root, &["propose", "store", "../report.txt"], b"x", 2);
    execute(
        root,
        &["propose", "store", "report.txt", "--ttl", "3601"],
        b"x",
        2,
    );
    execute(root, &["check", "junk"], &vec![0; MAX_RECEIPT_BYTES + 1], 2);
    assert_eq!(
        read(root, &["list", "store"], b"", 0)
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let body = vec![b'a'; MAX_TEXT_BYTES];
    let p = read(root, &["propose", "store", "report.txt"], &body, 0);
    assert_eq!(p["content"].as_str().unwrap().as_bytes(), body);
}

fn broken_delivery(root: &Path, args: &[&str], input: &[u8]) {
    let (reader, writer) = io::pipe().unwrap();
    drop(reader);
    let mut child = cmd(root, args)
        .stdin(Stdio::piped())
        .stdout(writer)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(5));
    let msg = String::from_utf8(out.stderr).unwrap();
    assert!(msg.contains("may have committed") && msg.contains("hearth list"));
    assert!(!msg.contains("storage I/O failure"));
}

#[test]
fn lost_delivery_is_not_failed_storage_or_a_reason_to_repeat() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    read(root, &["init", "store"], b"", 0);
    broken_delivery(root, &["propose", "store", "private.txt"], b"confidential");
    let runs = read(root, &["list", "store"], b"", 0);
    let row = &runs[0];
    assert_eq!(row.as_object().unwrap().len(), 4);
    assert!(row.get("target").is_none() && row.get("content").is_none());
    assert!(!runs.to_string().contains("private") && !runs.to_string().contains("confidential"));
    let id = row["run_id"].as_str().unwrap();
    let preview = read(root, &["show", "store", id], b"", 0);
    assert_eq!(preview["content"], "confidential");
    let digest = preview["proposal_digest"].as_str().unwrap();
    broken_delivery(root, &["approve", "store", id, digest], b"");
    assert_eq!(
        read(root, &["show", "store", id], b"", 0)["state"],
        "approved"
    );
    broken_delivery(root, &["apply", "store", id], b"");
    assert_eq!(
        read(root, &["verify", "store", id], b"", 0)["verdict"],
        "verified"
    );
    execute(root, &["apply", "store", id], b"", 3);
    assert_eq!(
        read(root, &["list", "store"], b"", 0)
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn eight_processes_one_execution_fence() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let p = setup(root);
    let id = p["run_id"].as_str().unwrap();
    read(
        root,
        &[
            "approve",
            "store",
            id,
            p["proposal_digest"].as_str().unwrap(),
        ],
        b"",
        0,
    );
    let mut codes = thread::scope(|scope| {
        let start = Arc::new(Barrier::new(8));
        let workers = (0..8)
            .map(|_| {
                let go = start.clone();
                scope.spawn(move || {
                    go.wait();
                    cmd(root, &["apply", "store", id])
                        .output()
                        .unwrap()
                        .status
                        .code()
                        .unwrap()
                })
            })
            .collect::<Vec<_>>();
        workers
            .into_iter()
            .map(|w| w.join().unwrap())
            .collect::<Vec<_>>()
    });
    codes.sort_unstable();
    assert_eq!(codes, [0, 3, 3, 3, 3, 3, 3, 3]);
    let r = read(root, &["export", "store", id], b"", 0);
    let history = r["entries"].as_array().unwrap();
    assert_eq!(history.len(), 4);
    assert!(history[2]["fact"]["intent"].is_object());
    assert!(history[3]["fact"]["verified"].is_object());
    println!("one grant, eight processes: {codes:?}");
}
