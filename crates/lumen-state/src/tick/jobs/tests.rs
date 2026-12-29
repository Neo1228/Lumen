//! Every job field and `poll_*` function has a registry slot.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "tests") {
                continue;
            }
            source_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "tests.rs" || name.ends_with("_tests.rs") {
                continue;
            }
            out.push(path);
        }
    }
}

/// Next `(owner, body)` of a struct in `source` from `*cursor` on; advances past the body.
fn next_struct<'a>(source: &'a str, cursor: &mut usize) -> Option<(&'a str, &'a str)> {
    let bytes = source.as_bytes();
    let found = source[*cursor..].find("struct ")?;
    let start = *cursor + found + "struct ".len();
    let mut name_end = start;
    while name_end < bytes.len()
        && (bytes[name_end].is_ascii_alphanumeric() || bytes[name_end] == b'_')
    {
        name_end += 1;
    }
    let owner = &source[start..name_end];
    let brace_rel = source[name_end..].find('{')?;
    let brace = name_end + brace_rel;
    let mut depth = 0usize;
    let mut end = brace;
    for (offset, ch) in source[brace..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end = brace + offset;
                    break;
                }
            }
            _ => {}
        }
    }
    let body_end = end.max(brace + 1);
    *cursor = body_end;
    Some((owner, &source[brace + 1..body_end]))
}

/// Top-level fields of a struct body, each trimmed with comments and attributes removed.
fn struct_fields(body: &str) -> Vec<String> {
    let mut field = String::new();
    let mut nested = 0usize;
    let mut fields = Vec::new();
    for ch in body.chars() {
        match ch {
            '{' => nested += 1,
            '}' => nested = nested.saturating_sub(1),
            ',' if nested == 0 => fields.push(std::mem::take(&mut field)),
            _ if nested == 0 => field.push(ch),
            _ => {}
        }
    }
    fields.push(field);
    fields
        .into_iter()
        .map(|text| {
            let cleaned: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|line| {
                    !line.is_empty() && !line.starts_with("//") && !line.starts_with("#[")
                })
                .collect();
            cleaned.join(" ")
        })
        .collect()
}

/// `(field name, field type)` when `field` declares a valid field name and a type.
fn field_name_and_type(field: &str) -> Option<(&str, &str)> {
    let (field_name, field_type) = field.split_once(": ")?;
    let field_name = field_name
        .rsplit([' ', '\t', '\n'])
        .next()
        .unwrap_or("")
        .trim();
    if field_name.is_empty()
        || !field_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    Some((field_name, field_type))
}

/// True when the field names or holds a background job or channel.
fn is_job_field(field_name: &str, field_type: &str) -> bool {
    let words: Vec<&str> = field_type
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
        .collect();
    if words.contains(&"Sender") || words.contains(&"bool") {
        return false;
    }
    words
        .iter()
        .any(|word| *word == "Job" || word.ends_with("Job"))
        || words.contains(&"Receiver")
        || field_name.ends_with("_job")
        || field_name.ends_with("_rx")
}

/// `(struct, field)` pairs whose type names or holds a background job or channel.
fn job_fields(source: &str, out: &mut Vec<(String, String)>) {
    let mut cursor = 0;
    while let Some((owner, body)) = next_struct(source, &mut cursor) {
        for field in struct_fields(body) {
            let Some((field_name, field_type)) = field_name_and_type(&field) else {
                continue;
            };
            if is_job_field(field_name, field_type) {
                out.push((owner.to_owned(), field_name.to_owned()));
            }
        }
    }
}

fn poll_functions(source: &str, out: &mut Vec<String>) {
    let mut cursor = 0;
    while let Some(found) = source[cursor..].find("fn poll_") {
        let start = cursor + found + "fn ".len();
        let mut end = start;
        let bytes = source.as_bytes();
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        out.push(source[start..end].to_owned());
        cursor = end;
    }
}

#[test]
fn every_job_field_and_poll_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    source_files(&root, &mut files);
    assert!(!files.is_empty(), "source files found");

    let mut fields = Vec::new();
    let mut polls = Vec::new();
    for path in &files {
        let Ok(source) = fs::read_to_string(path) else {
            continue;
        };
        if path.parent().is_some_and(|dir| dir.ends_with("tick/jobs")) {
            continue;
        }
        job_fields(&source, &mut fields);
        poll_functions(&source, &mut polls);
    }

    let covered_fields: HashSet<&str> = JOBS
        .iter()
        .flat_map(|slot| slot.covers_fields.iter().copied())
        .collect();
    let covered_polls: HashSet<&str> = JOBS
        .iter()
        .flat_map(|slot| slot.covers_polls.iter().copied())
        .collect();
    let mut seen = HashSet::new();
    for slot in JOBS.iter() {
        assert!(
            seen.insert(slot.name()),
            "duplicate job slot name {}",
            slot.name()
        );
    }

    let unregistered_fields: Vec<&(String, String)> = fields
        .iter()
        .filter(|(owner, field)| {
            let qualified = format!("{owner}.{field}");
            !covered_fields.contains(qualified.as_str()) && !covered_fields.contains(field.as_str())
        })
        .collect();
    assert!(
        unregistered_fields.is_empty(),
        "job fields missing from the tick registry: {unregistered_fields:?}"
    );

    let unregistered_polls: Vec<&str> = polls
        .iter()
        .filter(|poll| !covered_polls.contains(poll.as_str()))
        .map(String::as_str)
        .collect();
    assert!(
        unregistered_polls.is_empty(),
        "poll_* functions missing from the tick registry: {unregistered_polls:?}"
    );
}

/// Headless `--snap`/`--tree` wait only for work that changes the frame; the nav scans can
/// outlast the settle budget in a checkout with many worktrees, so the tick polls that slot
/// but nothing awaits it.
#[test]
fn the_nav_scan_slot_is_not_awaited_by_headless_settle() {
    let nav = JOBS.iter().find(|slot| slot.name == "nav");
    assert!(nav.is_some_and(|slot| !slot.settle()));
}

#[test]
fn settled_slots_report_when_they_are_pending() {
    for slot in JOBS.iter() {
        if slot.settle() {
            assert!(
                slot.pending.is_some(),
                "settled slot {} must report pending",
                slot.name()
            );
        }
    }
}
