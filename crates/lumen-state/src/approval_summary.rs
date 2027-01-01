//! What an approval card says before the details: one line about what will happen, whether it
//! can be undone, and why Lumen asks when nothing more specific already says so.

use std::path::Path;

use lumen_provider::{ApprovalKind, ApprovalPreview, ChangeKind, HarnessMode, PreviewFile};

use crate::State;
use crate::approvals::Owner;
use crate::checkpoints::MAX_OBJECT_BYTES;
use lumen_i18n::{Arg, tr, tr_args};
use lumen_provider::approval_risk::ApprovalRisk;

/// What a tool call will do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalSummary {
    /// "Edits 3 files in src/".
    pub headline: String,
    /// What checkpoints can take back; `None` when the call changes nothing.
    pub undo: Option<Undo>,
}

/// What the turn card's undo can take back of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undo {
    /// Every change it makes.
    All,
    /// Most files it changes in the folder; not ignored output, very large files or what else
    /// it does.
    Files,
    /// Nothing is promised.
    No,
}

enum Verb {
    Edit,
    Create,
    Delete,
}

/// The one file, or the number of files, a diff changes.
fn files_headline(files: &[PreviewFile]) -> String {
    let verb = if files.iter().all(|file| file.kind == ChangeKind::Deleted) {
        Verb::Delete
    } else if files.iter().all(|file| file.kind == ChangeKind::Added) {
        Verb::Create
    } else {
        Verb::Edit
    };
    if let [file] = files {
        let name = file.path.rsplit('/').next().unwrap_or(&file.path);
        let name = lumen_core::visible::reveal(name);
        let id = match verb {
            Verb::Edit => "ui_polish.outcome.edit_one",
            Verb::Create => "ui_polish.outcome.create_one",
            Verb::Delete => "ui_polish.outcome.delete_one",
        };
        return tr_args(id, &[("name", Arg::Str(&name))]);
    }
    let n = ("n", Arg::Usize(files.len()));
    let delete = matches!(verb, Verb::Delete);
    match common_dir(files) {
        Some(place) => {
            let place = lumen_core::visible::reveal(&place);
            let id = if delete {
                "ui_polish.outcome.delete_many_in"
            } else {
                "ui_polish.outcome.edit_many_in"
            };
            tr_args(id, &[n, ("place", Arg::Str(&place))])
        }
        None => {
            let id = if delete {
                "ui_polish.outcome.delete_many"
            } else {
                "ui_polish.outcome.edit_many"
            };
            tr_args(id, &[n])
        }
    }
}

/// The deepest folder that holds every file, with its trailing slash.
fn common_dir(files: &[PreviewFile]) -> Option<String> {
    let mut dirs = files.iter().map(|file| {
        file.path
            .rsplit_once('/')
            .map_or("", |(dir, _)| dir)
            .split('/')
            .collect::<Vec<_>>()
    });
    let mut common = dirs.next()?;
    for dir in dirs {
        let shared = common.iter().zip(&dir).take_while(|(a, b)| a == b).count();
        common.truncate(shared);
    }
    let joined = common.join("/");
    (!joined.is_empty()).then(|| format!("{joined}/"))
}

/// Whether a checkpoint keeps every file of this diff: inside the workspace and readable.
fn kept_by_checkpoints(files: &[PreviewFile]) -> bool {
    files.iter().all(|file| {
        file.unseen.is_none()
            && !file.path.starts_with('/')
            && !file
                .path
                .split('/')
                .any(|part| part == ".." || part == ".git")
    })
}

/// The words of a tool name: split at `_`, `-`, spaces and where camel case turns.
fn name_words(tool: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut lower_before = false;
    for ch in tool.chars() {
        if !ch.is_alphanumeric() {
            words.push(String::new());
            lower_before = false;
            continue;
        }
        if ch.is_uppercase() && lower_before {
            words.push(String::new());
        }
        lower_before = ch.is_lowercase() || ch.is_numeric();
        if let Some(word) = words.last_mut() {
            word.extend(ch.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

fn is_command(tool: &str) -> bool {
    matches!(
        tool.to_ascii_lowercase().as_str(),
        "bash"
            | "shell"
            | "powershell"
            | "terminal"
            | "exec"
            | "execute"
            | "local_shell"
            | "shell_command"
            | "exec_command"
            | "run_command"
            | "run_commands"
            | "run_shell_command"
            | "run_terminal_cmd"
            | "run_terminal_command"
    )
}

/// Words that say a call changes something; they outweigh any word that says it only looks.
const CHANGES: &[&str] = &[
    "add",
    "append",
    "apply",
    "clear",
    "commit",
    "copy",
    "create",
    "delete",
    "destroy",
    "drop",
    "edit",
    "insert",
    "kill",
    "merge",
    "move",
    "multiedit",
    "patch",
    "post",
    "push",
    "put",
    "remove",
    "rename",
    "replace",
    "reset",
    "run",
    "save",
    "send",
    "set",
    "update",
    "upload",
    "write",
];
const READS: &[&str] = &["glob", "grep", "list", "ls", "read", "search", "view"];

/// The headline and undo answer of a call that carries no diff. `snapshots` says whether the
/// run's commands are checkpointed. A name that is not understood promises nothing.
fn call_summary(tool: &str, risk: Option<ApprovalRisk>, snapshots: bool) -> (String, Option<Undo>) {
    if let Some((server, name)) = tool
        .strip_prefix("mcp__")
        .and_then(|rest| rest.split_once("__"))
    {
        let text = tr_args(
            "ui_polish.outcome.uses_from",
            &[("tool", Arg::Str(name)), ("server", Arg::Str(server))],
        );
        return (text, Some(Undo::No));
    }
    if is_command(tool) {
        let id = match risk {
            Some(ApprovalRisk::Delete) => "ui_polish.outcome.command_deletes",
            Some(ApprovalRisk::ForcePush) => "ui_polish.outcome.command_rewrites",
            _ => "ui_polish.outcome.command",
        };
        // A risky command may delete ignored files or reach past the folder.
        let undo = match risk {
            None | Some(ApprovalRisk::SecretFile) if snapshots => Undo::Files,
            _ => Undo::No,
        };
        return (tr(id), Some(undo));
    }
    let words = name_words(tool);
    let has = |set: &[&str]| words.iter().any(|word| set.contains(&word.as_str()));
    let changes = has(CHANGES);
    let web = has(&["web", "url", "webfetch", "websearch"]);
    if changes
        && has(&[
            "file",
            "files",
            "folder",
            "directory",
            "notebook",
            "edit",
            "multiedit",
            "patch",
            "write",
        ])
    {
        (tr("ui_polish.outcome.change"), Some(Undo::No))
    } else if !changes && web && has(&["fetch", "search", "read", "get", "webfetch", "websearch"]) {
        (tr("ui_polish.outcome.web"), None)
    } else if !changes && !web && has(READS) {
        (tr("ui_polish.outcome.read"), None)
    } else {
        let name = lumen_core::visible::reveal(tool);
        let text = tr_args("ui_polish.outcome.uses", &[("tool", Arg::Str(&name))]);
        (text, Some(Undo::No))
    }
}

/// Whether the agent behind `provider` reports what its shell commands write to checkpoints.
/// Codex and ACP agents run theirs without a snapshot.
fn snapshots_commands(provider: &str) -> bool {
    !provider.is_empty() && lumen_provider::provider_traits(provider).snapshots_commands
}

impl State {
    /// What pending tool call `id` will do. Plans, questions and the other cards have their own
    /// words and get `None`.
    #[must_use]
    pub fn approval_summary(&self, id: u64) -> Option<ApprovalSummary> {
        let extra = self.chat.approval.gate.extra(id);
        if extra.kind != ApprovalKind::Tool {
            return None;
        }
        let pending = self.chat.approval.gate.pending();
        let item = pending.iter().find(|item| item.id == id)?;
        // A turn on another computer keeps no checkpoint here; a subagent's provider is not
        // known, so its commands are promised nothing.
        let turn = match item.owner {
            Owner::Turn(turn) => self.chat.turn.turn(turn),
            Owner::Agent(_) => None,
        };
        let remote = turn.is_some_and(|(session, _)| self.remote_chat(session).is_some());
        let (headline, undo) = match item.diff() {
            Some(preview) if !preview.files.is_empty() => {
                let undo = if remote || extra.context.blocked_path.is_some() {
                    Undo::No
                } else {
                    let session = turn.map_or("", |(session, _)| session);
                    self.undo_of_diff(preview, session, &self.approval_cwd(item))
                };
                (files_headline(&preview.files), Some(undo))
            }
            _ => {
                let snapshots =
                    !remote && turn.is_some_and(|(_, run)| snapshots_commands(&run.provider));
                call_summary(&item.tool, self.approval_risk(id), snapshots)
            }
        };
        Some(ApprovalSummary { headline, undo })
    }

    /// What checkpoints keep of a diff's files, within their size and count limits.
    fn undo_of_diff(&self, preview: &ApprovalPreview, session: &str, cwd: &Path) -> Undo {
        if !kept_by_checkpoints(&preview.files) {
            return Undo::No;
        }
        // One file too large to store stops the whole turn from being restored.
        let too_large = preview.files.iter().any(|file| {
            let added: usize = file
                .hunks
                .iter()
                .flat_map(|hunk| &hunk.lines)
                .map(|line| line.text.len())
                .sum();
            added > MAX_OBJECT_BYTES
                || std::fs::metadata(cwd.join(&file.path))
                    .is_ok_and(|meta| meta.len() > MAX_OBJECT_BYTES as u64)
        });
        let paths: Vec<&str> = preview
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        if too_large {
            Undo::No
        } else if preview.truncated || !self.chat.checkpoints.turn_holds(session, &paths) {
            Undo::Files
        } else {
            Undo::All
        }
    }

    /// Why Lumen asks about tool call `id`, for a card that shows no risk, reason, network or
    /// secret line of its own. `None` in Build, the default mode, where asking first is what
    /// every card would say.
    #[must_use]
    pub fn approval_default_why(&self, id: u64) -> Option<String> {
        let extra = self.chat.approval.gate.extra(id);
        let context = &extra.context;
        if extra.kind != ApprovalKind::Tool
            || context.reason.is_some()
            || context.network
            || context.leaves
            || !context.secrets.is_empty()
            || self.approval_risk(id).is_some()
            || (!context.explicit && self.models.mode == HarnessMode::Build)
        {
            return None;
        }
        Some(tr(if context.explicit {
            "ui_polish.why.rule"
        } else if self.models.mode == HarnessMode::AcceptEdits {
            "ui_polish.why.not_plain_edit"
        } else {
            "ui_polish.why.ask_first"
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, kind: ChangeKind) -> PreviewFile {
        PreviewFile {
            path: path.to_owned(),
            kind,
            base_hash: None,
            added: 1,
            removed: 0,
            hunks: Vec::new(),
            unseen: None,
        }
    }

    #[test]
    fn approval_headline_names_the_files_and_their_folder() {
        use ChangeKind::{Added, Deleted, Modified};
        assert_eq!(files_headline(&[file("src/a.rs", Modified)]), "Edits a.rs");
        assert_eq!(files_headline(&[file("new.txt", Added)]), "Creates new.txt");
        assert_eq!(
            files_headline(&[
                file("src/a.rs", Modified),
                file("src/x/b.rs", Added),
                file("src/c.rs", Modified),
            ]),
            "Edits 3 files in src/"
        );
        assert_eq!(
            files_headline(&[file("a.rs", Deleted), file("src/b.rs", Deleted)]),
            "Deletes 2 files"
        );
    }

    #[test]
    fn approval_undo_is_promised_only_for_files_a_checkpoint_keeps() {
        let inside = [file("src/a.rs", ChangeKind::Modified)];
        assert!(kept_by_checkpoints(&inside));
        for path in ["/etc/hosts", "../x", ".git/config"] {
            assert!(
                !kept_by_checkpoints(&[file(path, ChangeKind::Modified)]),
                "{path}"
            );
        }
    }

    #[test]
    fn approval_names_are_matched_by_whole_words_and_unknown_promises_nothing() {
        let undo = |tool| call_summary(tool, None, true).1;
        for tool in [
            "read_file",
            "ReadFile",
            "list_dir",
            "grep",
            "web_fetch",
            "WebSearch",
        ] {
            assert_eq!(undo(tool), None, "{tool}");
        }
        for tool in [
            "update_spreadsheet",
            "delete_url",
            "spreadsheet",
            "thread_dump",
            "curl",
            "browser_click",
            "get_and_delete",
            "executeTrade",
            "bashful",
        ] {
            assert_eq!(undo(tool), Some(Undo::No), "{tool}");
        }
        assert_eq!(call_summary("delete_url", None, true).0, "Uses delete_url");
        assert_eq!(call_summary("write_file", None, true).0, "Changes files");
        assert_eq!(
            call_summary("mcp__db__query", None, true).0,
            "Uses query from db"
        );
    }

    #[test]
    fn approval_command_undo_needs_a_snapshotting_run() {
        assert_eq!(call_summary("run_command", None, true).1, Some(Undo::Files));
        assert_eq!(call_summary("Bash", None, false).1, Some(Undo::No));
        let delete = call_summary("run_command", Some(ApprovalRisk::Delete), true);
        assert_eq!(
            delete,
            (
                "Runs a command that deletes files".to_owned(),
                Some(Undo::No)
            )
        );
        assert!(snapshots_commands("claude-cli") && snapshots_commands("openai"));
        for provider in ["codex-cli", "acp-omp", "acp-remote-host", ""] {
            assert!(!snapshots_commands(provider), "{provider}");
        }
    }

    #[test]
    fn approval_undo_respects_the_checkpoint_limits() {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-summary", "caps");
        let state = State::new_with_data_dir(data.to_path_buf());
        let preview = |files: Vec<PreviewFile>, truncated| ApprovalPreview {
            files,
            truncated,
            full: Default::default(),
        };
        let one = || vec![file("a.rs", ChangeKind::Modified)];
        let undo = |preview: &ApprovalPreview| state.undo_of_diff(preview, "chat", &data);
        assert_eq!(undo(&preview(one(), false)), Undo::All);
        assert_eq!(undo(&preview(one(), true)), Undo::Files);
        let many = (0..201)
            .map(|n| file(&format!("f{n}"), ChangeKind::Added))
            .collect();
        assert_eq!(undo(&preview(many, false)), Undo::Files);
        let large = std::fs::File::create(data.join("a.rs")).expect("file");
        large.set_len(MAX_OBJECT_BYTES as u64 + 1).expect("size");
        assert_eq!(undo(&preview(one(), false)), Undo::No);
    }
}
