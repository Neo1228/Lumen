//! What an approval card says before the details: one line about what will happen, whether it
//! can be undone, and why Lumen asks when nothing more specific already says so.

use lumen_provider::{ApprovalKind, ChangeKind, HarnessMode, PreviewFile};

use crate::State;
use crate::approval_risk::ApprovalRisk;
use crate::i18n::{Arg, tr, tr_args};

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
    /// The files a command writes in the folder; not what else it does.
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

fn is_command(tool: &str) -> bool {
    ["bash", "shell", "command", "exec", "terminal"]
        .iter()
        .any(|word| tool.contains(word))
}

/// The headline and undo answer of a call that carries no diff.
fn call_summary(tool: &str, risk: Option<ApprovalRisk>) -> (String, Option<Undo>) {
    let lower = tool.to_ascii_lowercase();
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
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if is_command(&lower) {
        let id = match risk {
            Some(ApprovalRisk::Delete) => "ui_polish.outcome.command_deletes",
            Some(ApprovalRisk::ForcePush) => "ui_polish.outcome.command_rewrites",
            _ => "ui_polish.outcome.command",
        };
        // A risky command may delete ignored files or reach past the folder.
        let undo = match risk {
            None | Some(ApprovalRisk::SecretFile) => Undo::Files,
            Some(_) => Undo::No,
        };
        (tr(id), Some(undo))
    } else if has(&["web", "fetch", "url", "browser"]) {
        (tr("ui_polish.outcome.web"), None)
    } else if has(&[
        "write", "edit", "patch", "replace", "create", "delete", "remove",
    ]) {
        (tr("ui_polish.outcome.change"), Some(Undo::No))
    } else if has(&["read", "list", "glob", "grep", "search"]) {
        (tr("ui_polish.outcome.read"), None)
    } else {
        let name = lumen_core::visible::reveal(tool);
        let text = tr_args("ui_polish.outcome.uses", &[("tool", Arg::Str(&name))]);
        (text, Some(Undo::No))
    }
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
        let (headline, undo) = match item.diff() {
            Some(preview) if !preview.files.is_empty() => {
                let kept =
                    extra.context.blocked_path.is_none() && kept_by_checkpoints(&preview.files);
                let undo = if kept { Undo::All } else { Undo::No };
                (files_headline(&preview.files), Some(undo))
            }
            _ => call_summary(&item.tool, self.approval_risk(id)),
        };
        Some(ApprovalSummary { headline, undo })
    }

    /// Why Lumen asks about tool call `id`, for a card that shows no risk, reason, network or
    /// secret line of its own.
    #[must_use]
    pub fn approval_default_why(&self, id: u64) -> Option<String> {
        let extra = self.chat.approval.gate.extra(id);
        let context = &extra.context;
        if extra.kind != ApprovalKind::Tool
            || context.reason.is_some()
            || context.network
            || !context.secrets.is_empty()
            || self.approval_risk(id).is_some()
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
        assert_eq!(call_summary("run_command", None).1, Some(Undo::Files));
        assert_eq!(
            call_summary("run_command", Some(ApprovalRisk::Delete)).1,
            Some(Undo::No)
        );
        assert_eq!(call_summary("web_fetch", None).1, None);
        assert_eq!(call_summary("read_file", None).1, None);
        assert_eq!(
            call_summary("run_command", Some(ApprovalRisk::Delete)).0,
            "Runs a command that deletes files"
        );
        assert_eq!(call_summary("mcp__db__query", None).0, "Uses query from db");
    }
}
