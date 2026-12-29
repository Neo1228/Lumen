//! A crash or a full disk can cut a ledger at any byte, inside a character too.

use std::fs;

use lumen_common::testutil::TestDir;

use super::*;

fn chat(name: &str) -> (TestDir, State, String) {
    let dir = TestDir::with_prefix("lumen-evidence-torn", name);
    let state = State::new_with_data_dir(dir.to_path_buf());
    let session = state.active_session_id();
    (dir, state, session)
}

fn line(ts: usize) -> String {
    format!("{{\"ts\":{ts},\"kind\":\"file\",\"path\":\"f\",\"added\":1,\"removed\":0}}\n")
}

/// `records` whole lines, then a prompt cut after two of the three bytes of `한`.
fn torn(records: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..records).map(line).collect::<String>().into_bytes();
    bytes.extend_from_slice(b"{\"ts\":9,\"kind\":\"prompt\",\"text\":\"");
    bytes.extend_from_slice(&"한".as_bytes()[..2]);
    bytes
}

#[test]
fn a_torn_multibyte_line_costs_only_itself_in_the_evidence_ledger() {
    let (_dir, mut state, session) = chat("one-line");
    let path = ledger_path(&state.host.data_dir, &session);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(&path, torn(1)).expect("ledger");
    assert_eq!(
        read_records(&path).len(),
        1,
        "the whole record is still read"
    );

    state.evidence_approval(&session, "run_command", "ls", true);

    assert_eq!(
        read_records(&path).len(),
        2,
        "the next record has its own line"
    );
}

#[test]
fn compaction_keeps_the_records_of_an_evidence_ledger_with_a_torn_line() {
    let (_dir, mut state, session) = chat("compaction");
    let path = ledger_path(&state.host.data_dir, &session);
    fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    fs::write(&path, torn(SESSION_MAX_RECORDS)).expect("ledger");

    state.evidence_approval(&session, "run_command", "ls", true);

    let records = read_records(&path);
    assert!(records.len() > SESSION_MAX_RECORDS / 2, "{}", records.len());
    assert!(matches!(
        records.last().map(|(record, _)| &record.item),
        Some(EvidenceItem::Approval { .. })
    ));
}
