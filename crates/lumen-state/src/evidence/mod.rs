//! The evidence ledger: one append-only record per chat of what its turns were asked, ran,
//! changed, were allowed to do and spent, and how each reply's claims compare with that record.
//!
//! Records are redacted before they are written, live in `<data dir>/evidence/<chat>.jsonl`
//! readable only by the user, and stay within [`SESSION_MAX_BYTES`] per chat and
//! [`TOTAL_MAX_BYTES`] overall. Nothing is sent anywhere.

mod claims;
mod scene;
mod services;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lumen_common::ToolStatus;
use lumen_core::session::ToolNote;
use lumen_core::timeutil::now_secs;
use lumen_provider::{ChatEvent, FileChange, ToolKind, head_tail};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::chat_compact::SummaryOutcome;
use crate::session::shareable_text;
use crate::status::StatusMessage;

use claims::{Act, RunResult};
pub use claims::{CheckKind, Claim, Verdict};

mod export_markdown;
mod ledger;
mod record;
mod state;
use ledger::*;
pub(crate) use ledger::{ledger_path, purge_deleted, read_records};
pub(crate) use record::EvidenceState;
use record::*;
pub use record::{EvidenceItem, EvidenceRecord};

const DIR: &str = "evidence";
/// Largest one chat's ledger grows before its oldest records are dropped.
const SESSION_MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Most records one chat keeps.
pub(crate) const SESSION_MAX_RECORDS: usize = 20_000;
/// Largest all ledgers together; the longest untouched chats are removed first.
const TOTAL_MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FILES: usize = 500;
const PROMPT_CHARS: usize = 8_000;
const DETAIL_CHARS: usize = 2_000;
const OUTPUT_CHARS: usize = 2_000;
pub(crate) const TRASH: &str = "deleted";
/// Lies beside a trashed ledger while its delete can be undone: its age says since when.
const UNDOABLE: &str = "undoable";
/// How long another process leaves a trashed ledger alone: the undo window and some slack.
const TRASH_KEPT: std::time::Duration =
    crate::session_undo::UNDO_WINDOW.saturating_add(std::time::Duration::from_secs(5));
/// Most spend and file records waiting for a host that forwards them.
const FEED_MAX: usize = 512;
const LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(test)]
mod torn_tests;

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;

    use super::*;

    #[test]
    fn a_ledger_with_newer_words_and_fields_keeps_every_record_it_knows() {
        let dir = TestDir::new("evidence-newer");
        let path = dir.join("chat.jsonl");
        fs::write(
            &path,
            concat!(
                r#"{"ts":1,"kind":"approval","tool":"a","detail":"b","allowed":false,"by":"timeout"}"#,
                "\n",
                r#"{"ts":2,"kind":"approval","tool":"a","detail":"b","allowed":true,"by":"watch","device":"x"}"#,
                "\n",
                r#"{"ts":3,"kind":"a_newer_kind","x":1}"#,
                "\n",
                r#"{"ts":4,"kind":"file","path":"a.rs","added":1,"removed":0,"during_turn":true}"#,
                "\n",
            ),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let seen: Vec<u64> = read_records(&path)
            .iter()
            .map(|(record, _)| record.ts)
            .collect();
        assert_eq!(seen, [1, 2, 4]);
    }

    #[test]
    fn the_recorder_and_the_engine_take_the_same_ledger_lock() {
        let dir = TestDir::new("evidence-lock");
        let path = dir.join("evidence").join("orchestration-r.jsonl");
        let held = lumen_common::fslock::lock_file(
            &lumen_orchestration::ledger::lock_path(&path),
            LOCK_TIMEOUT,
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || lumen_provider::record::append_ledger(&path, "{}\n"))
        };
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!path.exists(), "it did not wait");
        drop(held);
        assert!(writer.join().is_ok_and(|written| written.is_ok()));
        assert!(path.exists());
    }

    #[test]
    fn a_deleted_chats_restore_copies_go_with_its_ledger() {
        let dir = TestDir::new("evidence-purge");
        let folder = dir.join(DIR);
        fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{err}"));
        fs::write(folder.join("gone.deleted"), "").unwrap_or_else(|err| panic!("{err}"));
        let point = |session: &str| {
            let point = dir.join("restore").join(session).join("1-000000");
            fs::create_dir_all(&point).unwrap_or_else(|err| panic!("{err}"));
            point
        };
        let (gone, kept) = (point("gone"), point("kept"));
        purge_deleted(&dir);
        assert!(!gone.exists() && kept.exists());
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    #[test]
    fn rows_say_who_answered_and_which_files_no_tool_reported() {
        let dir = TestDir::new("evidence-surfaces");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.evidence_approval_by("chat", "run_command", "ls", false, Some("phone"));
        lumen_provider::record::append_ledger(
            &ledger_path(&dir, "chat"),
            "{\"ts\":1,\"kind\":\"file\",\"path\":\"a\",\"added\":1,\"removed\":0,\"during_turn\":true}\n",
        )
        .expect("row");
        let records = read_records(&ledger_path(&dir, "chat"));
        assert!(records.iter().any(|(record, _)| matches!(
            &record.item,
            EvidenceItem::Approval { by, allowed: false, .. } if by == "phone"
        )));
        assert!(records.iter().any(|(record, _)| matches!(
            record.item,
            EvidenceItem::File {
                during_turn: true,
                ..
            }
        )));
    }

    #[test]
    fn the_claims_revision_changes_only_with_the_claims() {
        let dir = TestDir::new("evidence-revision");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.evidence_prompt("chat", "go", "p", "m");
        assert_eq!(state.evidence_claims_revision("chat"), 0);
        state.evidence_reply("chat", "All tests pass.", true);
        let first = state.evidence_claims_revision("chat");
        assert_ne!(first, 0);
        state.evidence_prompt("chat", "again", "p", "m");
        assert_eq!(state.evidence_claims_revision("chat"), first);
        state.evidence_reply("chat", "The build succeeds.", true);
        assert_ne!(state.evidence_claims_revision("chat"), first);
    }
}
