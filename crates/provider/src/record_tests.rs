#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]

use lumen_common::testutil::TestDir;

use super::*;

/// Lines large enough that two writers fill and trim one ledger several times.
fn line(writer: u32, number: u32) -> String {
    format!("{writer}:{number}:{}\n", "x".repeat(64 * 1024))
}

#[test]
fn two_writers_lose_no_record_while_the_ledger_is_trimmed() {
    const EACH: u32 = 200;
    let dir = TestDir::new("ledger-writers");
    let path = dir.join("evidence").join("bot.jsonl");
    std::thread::scope(|scope| {
        for writer in 0..2 {
            let path = &path;
            scope.spawn(move || {
                for number in 0..EACH {
                    append_ledger(path, &line(writer, number)).unwrap();
                }
            });
        }
    });
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.len() as u64 <= LEDGER_MAX_BYTES);
    // Trimming drops the oldest only: what is left of each writer runs to its last record
    // without a gap.
    let mut kept = [Vec::new(), Vec::new()];
    for row in text.lines() {
        let mut parts = row.splitn(3, ':');
        let writer: usize = parts.next().unwrap().parse().unwrap();
        let number: u32 = parts.next().unwrap().parse().unwrap();
        assert_eq!(parts.next().map(str::len), Some(64 * 1024), "a torn line");
        kept[writer].push(number);
    }
    assert!(kept.iter().any(|numbers| !numbers.is_empty()));
    for numbers in kept.iter().filter(|numbers| !numbers.is_empty()) {
        let first = numbers[0];
        let whole: Vec<u32> = (first..first + numbers.len() as u32).collect();
        assert_eq!(numbers, &whole, "a record went missing");
    }
    // The newest record of whoever wrote last is there.
    assert!(
        kept.iter()
            .any(|numbers| numbers.last() == Some(&(EACH - 1)))
    );
}

#[test]
fn a_torn_last_line_does_not_swallow_the_next_record() {
    let dir = TestDir::new("ledger-torn");
    let path = dir.join("evidence").join("bot.jsonl");
    append_ledger(&path, "{\"a\":1}\n").unwrap();
    // A crash mid-append, inside a multibyte character.
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"{\"to\xed\x95")
        .unwrap();
    append_ledger(&path, "{\"b\":2}\n").unwrap();
    append_ledger(&path, "{\"c\":3}\n").unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let lines: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    assert_eq!(lines[0], b"{\"a\":1}");
    assert_eq!(lines[2], b"{\"b\":2}", "glued onto the torn line");
    assert_eq!(
        lines[3], b"{\"c\":3}",
        "no blank line between whole records"
    );
    assert_eq!(lines.len(), 5);
}

fn changed(path: &Path) -> (PathBuf, TurnFile) {
    (
        path.to_path_buf(),
        TurnFile {
            change: FileChange {
                path: path.to_string_lossy().into_owned(),
                added: 1,
                removed: 1,
                before: FileContent::Bytes(b"before".to_vec()),
                after: FileContent::Bytes(b"after".to_vec()),
                executable: false,
            },
            during_turn: false,
        },
    )
}

fn point(data: &Path, session: &str) -> PathBuf {
    let file = data.join("file.txt");
    save_restore_point(data, session, &[changed(&file)]).unwrap()
}

#[test]
fn restore_copies_are_private_and_go_with_their_session_and_by_age_and_size() {
    let dir = TestDir::new("restore-retention");
    let first = point(&dir, "bot-ada-chat");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&first), 0o700);
        assert_eq!(mode(first.parent().unwrap()), 0o700);
        for file in std::fs::read_dir(&first).unwrap() {
            assert_eq!(mode(&file.unwrap().path()), 0o600);
        }
    }
    let other = point(&dir, "orchestration-run1");
    purge_restore_points(&dir, |name| name == restore_dir_name("bot-ada-chat"));
    assert!(!first.exists() && other.exists());

    // Older than the retention: gone, with the then empty session folder.
    let old = dir
        .join("restore")
        .join("bot-old-chat")
        .join(format!("{:024}-000000", 1));
    std::fs::create_dir_all(&old).unwrap();
    prune_restore_points(&dir);
    assert!(!old.parent().unwrap().exists() && other.exists());

    // Over the size bound: the oldest go first.
    let newest = point(&dir, "orchestration-run1");
    let size = std::fs::read_dir(&newest)
        .unwrap()
        .map(|file| file.unwrap().metadata().unwrap().len())
        .sum();
    prune_restore_to(&dir, 0, size);
    assert!(!other.exists() && newest.exists());
}
