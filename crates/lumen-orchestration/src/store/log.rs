//! Writing a run log: appends, the one-time change of format, and compaction under the caps.
//!
//! A format 2 log is `events.v2.jsonl`, a name older builds do not look for, so they never see,
//! drive or rewrite such a run.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::Store;
use crate::error::OrchestrationError;
use crate::model::{Event, Message, PermissionStatus, RUN_FORMAT, Run, TaskState};

pub(super) const LOG: &str = "events.v2.jsonl";
pub(super) const LOG_V1: &str = "events.jsonl";
/// The format 1 log after its run was converted.
const LOG_V1_KEPT: &str = "events.v1.jsonl";

/// Size a run log is kept under: a write that would pass it compacts the log first, and no new
/// agent or message is recorded past it.
pub(super) const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
/// Results, cancellations, decisions and closed dispatches may still be written up to here.
const HARD_LOG_BYTES: u64 = 2 * MAX_LOG_BYTES;
/// Answered permission requests a compacted log still tells of.
const ANSWERED_KEPT: usize = 128;

impl Store {
    /// Append records that belong together in one write, compacting the log when it would pass
    /// its cap. Callers wrap this in [`Store::with_lock`].
    pub fn append_events(&self, run_id: &str, events: &[Event]) -> Result<(), OrchestrationError> {
        let dir = self.run_dir(run_id)?;
        fs::create_dir_all(&dir).map_err(|err| {
            OrchestrationError::io(format!("cannot create {}", dir.display()), err)
        })?;
        self.upgrade(run_id)?;
        let path = dir.join(LOG);
        let mut lines = encode(events)?;
        let size = fs::metadata(&path).map_or(0, |meta| meta.len());
        let grown = size + lines.len() as u64;
        if grown > MAX_LOG_BYTES && size > 0 {
            let capped = self.adds_work(run_id, events)?;
            // Between the caps a compaction already ran and would rewrite the log for nothing.
            let grown = if capped || size <= MAX_LOG_BYTES || grown > HARD_LOG_BYTES {
                self.compact(run_id)? + lines.len() as u64
            } else {
                grown
            };
            let cap = if capped {
                MAX_LOG_BYTES
            } else {
                HARD_LOG_BYTES
            };
            if grown > cap {
                return Err(OrchestrationError::Full(format!(
                    "run '{run_id}' log is full ({cap} bytes): no new agent or message is added"
                )));
            }
        }
        let cannot = |what: &str, err| {
            OrchestrationError::io(format!("cannot {what} {}", path.display()), err)
        };
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|err| cannot("open", err))?;
        // A crash can leave half a line; the next record must not be glued onto it.
        if ends_mid_line(&mut file) {
            lines.insert(0, '\n');
        }
        file.write_all(lines.as_bytes())
            .map_err(|err| cannot("write", err))?;
        let _ = file.sync_data();
        Ok(())
    }

    /// Whether `events` start an agent or only carry mail: what stops at the lower cap.
    fn adds_work(&self, run_id: &str, events: &[Event]) -> Result<bool, OrchestrationError> {
        let mail = events.iter().all(|event| {
            matches!(
                event,
                Event::MessageAdded { .. } | Event::PermissionRequested { .. }
            )
        });
        if mail {
            return Ok(true);
        }
        self.inspect_run(run_id, |run| {
            events.iter().any(|event| {
                let Event::TaskUpdated { task } = event else {
                    return false;
                };
                let known = run.task(&task.id).map_or(0, |known| known.dispatches.len());
                task.dispatches.len() > known
            })
        })
    }

    /// Change a format 1 run to format 2, once. Call inside [`Store::with_lock`]. A run a newer
    /// Lumen wrote into is refused: it is read only.
    pub(crate) fn upgrade(&self, run_id: &str) -> Result<(), OrchestrationError> {
        let dir = self.run_dir(run_id)?;
        let (new, old) = (dir.join(LOG), dir.join(LOG_V1));
        let converted = new.is_file();
        if converted || old.is_file() {
            let read_only = match self.inspect_run(run_id, |run| run.read_only) {
                Ok(read_only) => read_only,
                // Without a header there is nothing to protect.
                Err(OrchestrationError::Corrupt(_)) => false,
                Err(err) => return Err(err),
            };
            if read_only {
                return Err(OrchestrationError::Newer(run_id.to_owned()));
            }
        }
        if !old.is_file() {
            return Ok(());
        }
        if !converted {
            match self.load_run(run_id) {
                Ok(mut run) => {
                    run.meta.format = RUN_FORMAT;
                    write_log(&new, run)?;
                }
                Err(OrchestrationError::Corrupt(_)) => return Ok(()),
                Err(err) => return Err(err),
            }
        }
        // The old log stays readable beside the new one, under a name no build drives.
        fs::rename(&old, dir.join(LOG_V1_KEPT))
            .map_err(|err| OrchestrationError::io(format!("cannot rename {}", old.display()), err))
    }

    /// Rewrite a run log as its header and one snapshot; returns the new size.
    fn compact(&self, run_id: &str) -> Result<u64, OrchestrationError> {
        let mut run = self.load_run(run_id)?;
        self.prune_permissions(&mut run);
        prune_messages(&mut run);
        write_log(&self.run_dir(run_id)?.join(LOG), run)
    }

    /// Drop all but the newest answered or abandoned requests of `run`, so a long run's log
    /// stays under its cap. The newest request stays: the next one is numbered after it.
    fn prune_permissions(&self, run: &mut Run) {
        let mut over: Vec<(u64, usize)> = run
            .permissions
            .iter()
            .enumerate()
            .filter(|(_, request)| {
                request.status != PermissionStatus::Pending
                    || self.is_abandoned(&request.run_id, &request.id)
            })
            .map(|(index, request)| (request.decided_at.unwrap_or(0), index))
            .collect();
        over.sort_unstable_by(|a, b| b.cmp(a));
        let dropped: HashSet<usize> = over
            .into_iter()
            .skip(ANSWERED_KEPT)
            .map(|(_, index)| index)
            .collect();
        let total = run.permissions.len();
        let mut index = 0;
        run.permissions.retain(|request| {
            let keep = !dropped.contains(&index) || index + 1 == total;
            index += 1;
            if !keep && let Ok(path) = self.waiter_path(&request.run_id, &request.id) {
                let _ = fs::remove_file(path);
            }
            keep
        });
    }
}

/// Drop the messages that were read, keeping the newest: the next one is numbered after it.
fn prune_messages(run: &mut Run) {
    let newest = run.messages.iter().filter_map(Message::number).max();
    let dropped: HashSet<String> = run
        .messages
        .iter()
        .filter(|message| message.number() != newest && was_read(run, message))
        .map(|message| message.id.clone())
        .collect();
    run.messages
        .retain(|message| !dropped.contains(&message.id));
    for ids in run.mailbox_reads.values_mut() {
        ids.retain(|id| !dropped.contains(id));
    }
}

/// A message to one recipient that read it, or a broadcast that the coordinator and every
/// unfinished task have read.
fn was_read(run: &Run, message: &Message) -> bool {
    if message.to != "*" && message.to != "all" {
        return message.read;
    }
    let read_by = |agent: &str| {
        run.mailbox_reads
            .get(agent)
            .is_some_and(|ids| ids.contains(&message.id))
    };
    run.tasks
        .iter()
        .filter(|task| {
            !matches!(
                task.state,
                TaskState::Passed | TaskState::Failed | TaskState::Cancelled
            )
        })
        .map(|task| task.id.as_str())
        .chain(["coordinator"])
        .filter(|agent| *agent != message.from)
        .all(read_by)
}

fn write_log(path: &Path, run: Run) -> Result<u64, OrchestrationError> {
    let text = encode(&[
        Event::RunCreated {
            meta: run.meta.clone(),
        },
        Event::Snapshot { run: Box::new(run) },
    ])?;
    lumen_core::fsutil::write_private(path, &text)
        .map_err(|err| OrchestrationError::io(format!("cannot rewrite {}", path.display()), err))?;
    Ok(text.len() as u64)
}

pub(crate) fn ends_mid_line(file: &mut File) -> bool {
    let mut last = [0_u8];
    file.seek(SeekFrom::End(-1)).is_ok() && file.read_exact(&mut last).is_ok() && last != *b"\n"
}

fn encode(events: &[Event]) -> Result<String, OrchestrationError> {
    let mut lines = String::new();
    for event in events {
        let line = serde_json::to_string(event).map_err(|err| {
            OrchestrationError::Invalid(format!("cannot encode orchestration event: {err}"))
        })?;
        lines.push_str(&line);
        lines.push('\n');
    }
    Ok(lines)
}
