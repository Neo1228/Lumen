//! Bounded log of recent companion actions, mirrored to a JSONL file.

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::fsio::{open_private_append, write_private_atomic};
use super::lock;
use crate::pwa::types::CompanionAction;

const ACTIONS_FILE: &str = "companion-actions.jsonl";
const MAX_RECENT_ACTIONS: usize = 200;
const MAX_ACTIONS_FILE_BYTES: u64 = 512 * 1024;

#[derive(Debug)]
pub(crate) struct ActionLog {
    recent: Mutex<VecDeque<CompanionAction>>,
    data_dir: PathBuf,
}

impl ActionLog {
    pub(crate) fn load(data_dir: &Path) -> Self {
        let mut recent: VecDeque<CompanionAction> =
            read_tail_text(&data_dir.join(ACTIONS_FILE), MAX_ACTIONS_FILE_BYTES)
                .map(|text| {
                    text.lines()
                        .filter_map(|line| serde_json::from_str::<CompanionAction>(line).ok())
                        .collect()
                })
                .unwrap_or_default();
        trim_front(&mut recent);
        Self {
            recent: Mutex::new(recent),
            data_dir: data_dir.to_path_buf(),
        }
    }

    /// Remember `action` and append it to the file (compacting the file when it outgrows its
    /// cap). Best effort: a failing disk must not fail the request that already took effect.
    pub(crate) fn record(&self, action: CompanionAction) {
        let Ok(mut entry) = serde_json::to_string(&action) else {
            return;
        };
        entry.push('\n');
        // Hold the lock across the file append so the file keeps the in-memory order.
        let mut recent = lock(&self.recent);
        recent.push_back(action);
        trim_front(&mut recent);
        let _ = std::fs::create_dir_all(&self.data_dir);
        let path = self.data_dir.join(ACTIONS_FILE);
        let before = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let written = open_private_append(&path)
            .and_then(|mut file| file.write_all(entry.as_bytes()))
            .is_ok();
        if written && before.saturating_add(entry.len() as u64) > MAX_ACTIONS_FILE_BYTES {
            compact(&path, &recent);
        }
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Vec<CompanionAction> {
        lock(&self.recent).iter().cloned().collect()
    }
}

fn trim_front(recent: &mut VecDeque<CompanionAction>) {
    while recent.len() > MAX_RECENT_ACTIONS {
        recent.pop_front();
    }
}

/// Rewrite the file with only the in-memory recent actions.
fn compact(path: &Path, actions: &VecDeque<CompanionAction>) {
    let mut body = String::new();
    for action in actions {
        if let Ok(line) = serde_json::to_string(action) {
            body.push_str(&line);
            body.push('\n');
        }
    }
    let _ = write_private_atomic(path, body.as_bytes());
}

/// The last `max_bytes` of a text file, starting at a line boundary.
fn read_tail_text(path: &Path, max_bytes: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len > max_bytes {
        file.seek(SeekFrom::Start(len - max_bytes)).ok()?;
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if len > max_bytes || bytes.len() as u64 > max_bytes {
        bytes.truncate(max_bytes as usize);
        // The cut most likely landed mid-line: drop the partial first line.
        match bytes.iter().position(|byte| *byte == b'\n') {
            Some(index) => {
                bytes.drain(..=index);
            }
            None => bytes.clear(),
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Result<crate::test_dir::TestDir, String> {
        crate::test_dir::TestDir::new(&format!("actions-{tag}"))
    }

    fn open(id: usize) -> CompanionAction {
        CompanionAction::OpenSession {
            id: format!("s{id}"),
        }
    }

    #[test]
    fn records_round_trip_through_the_file() -> Result<(), String> {
        let dir = scratch("roundtrip")?;
        let log = ActionLog::load(&dir);
        log.record(open(1));
        log.record(CompanionAction::Approval {
            id: 9,
            decision: "deny".into(),
        });
        let reloaded = ActionLog::load(&dir).snapshot();
        assert_eq!(reloaded, log.snapshot());
        assert_eq!(reloaded.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn memory_keeps_only_the_most_recent_actions() -> Result<(), String> {
        let dir = scratch("bounded")?;
        let log = ActionLog::load(&dir);
        for id in 0..MAX_RECENT_ACTIONS + 5 {
            log.record(open(id));
        }
        let snapshot = log.snapshot();
        assert_eq!(snapshot.len(), MAX_RECENT_ACTIONS);
        assert_eq!(snapshot.first(), Some(&open(5)));
        assert_eq!(snapshot.last(), Some(&open(MAX_RECENT_ACTIONS + 4)));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn file_is_compacted_when_it_outgrows_its_cap() -> Result<(), String> {
        let dir = scratch("compact")?;
        let log = ActionLog::load(&dir);
        let text = "x".repeat(1000);
        // 1,000 x ~1 KB crosses the 512 KB cap, and only 200 actions are kept in memory.
        for _ in 0..1000 {
            log.record(CompanionAction::Reply {
                session: "s".into(),
                text: text.clone(),
            });
        }
        let size = std::fs::metadata(dir.join(ACTIONS_FILE))
            .map_err(|e| e.to_string())?
            .len();
        assert!(size <= MAX_ACTIONS_FILE_BYTES, "file not compacted: {size}");
        let leftovers = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn tail_read_drops_the_partial_first_line() -> Result<(), String> {
        let dir = scratch("tail")?;
        let path = dir.join("log");
        std::fs::write(&path, "aaaa\nbbbb\ncccc\n").map_err(|e| e.to_string())?;
        assert_eq!(
            read_tail_text(&path, 100).as_deref(),
            Some("aaaa\nbbbb\ncccc\n")
        );
        assert_eq!(read_tail_text(&path, 10).as_deref(), Some("cccc\n"));
        assert_eq!(read_tail_text(&path, 3).as_deref(), Some(""));
        assert_eq!(read_tail_text(&dir.join("missing"), 3), None);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn load_skips_unparseable_lines() -> Result<(), String> {
        let dir = scratch("skip")?;
        let good = serde_json::to_string(&open(1)).map_err(|e| e.to_string())?;
        std::fs::write(
            dir.join(ACTIONS_FILE),
            format!("junk\n{good}\n{{\"kind\":\"x\"}}\n"),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(ActionLog::load(&dir).snapshot(), vec![open(1)]);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
