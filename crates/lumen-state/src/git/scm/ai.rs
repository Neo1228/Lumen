//! AI commit message: the staged diff goes to the active agent as a prompt and the reply fills
//! the commit box when the turn ends.

use super::{AiCommitPending, NoticeKind, ScmArea, ScmNotice};
use crate::State;
use crate::status::StatusMessage;

/// Staged diff bytes included in the prompt.
const MAX_DIFF_BYTES: usize = 60_000;

fn notice(s: &mut State, kind: NoticeKind, text: impl Into<String>) {
    let text = text.into();
    s.status = match kind {
        NoticeKind::Error => StatusMessage::error(text.clone()),
        NoticeKind::Info => StatusMessage::info(text.clone()),
    };
    s.scm.notice = Some(ScmNotice { kind, text });
}

/// The prompt that asks the active agent for a commit message of `diff`.
fn commit_message_prompt(diff: &str) -> String {
    let body = if diff.len() > MAX_DIFF_BYTES {
        let mut cut = MAX_DIFF_BYTES;
        while cut > 0 && !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("{}…[diff truncated]", &diff[..cut])
    } else {
        diff.to_owned()
    };
    format!(
        "Write a concise Git commit message for the staged changes below. Use the imperative mood, a subject line of at most 72 characters, and an optional body separated by a blank line. Reply with only the commit message, without code fences or commentary.\n\nStaged diff:\n{body}"
    )
}

/// The commit message in an agent reply: the contents of a fenced block when the reply has one,
/// otherwise the reply itself.
fn commit_message_from_reply(reply: &str) -> String {
    let trimmed = reply.trim();
    let lines: Vec<&str> = trimmed.lines().collect();
    if let Some(open) = lines
        .iter()
        .position(|line| line.trim_start().starts_with("```"))
        && let Some(close) = lines
            .iter()
            .enumerate()
            .skip(open + 1)
            .find(|(_, line)| line.trim_start().starts_with("```"))
            .map(|(index, _)| index)
    {
        let inner = lines[open + 1..close].join("\n");
        if !inner.trim().is_empty() {
            return inner.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

impl State {
    /// Ask the active agent for a commit message from the staged diff.
    pub fn scm_ai_commit(&mut self) {
        if self.busy() {
            notice(
                self,
                NoticeKind::Error,
                "Stop the active turn before generating a commit message",
            );
            return;
        }
        if self.scm.ai_commit.is_some() {
            notice(
                self,
                NoticeKind::Error,
                "A commit message is already being drafted",
            );
            return;
        }
        if self
            .scm
            .snapshot
            .as_ref()
            .is_some_and(|s| s.count(ScmArea::Staged) == 0)
        {
            notice(
                self,
                NoticeKind::Error,
                "Stage changes before asking for a commit message",
            );
            return;
        }
        self.scm.notice = Some(ScmNotice {
            kind: NoticeKind::Info,
            text: "Reading staged changes…".to_owned(),
        });
        self.git_task(
            &["diff", "--cached", "--no-color", "--no-ext-diff", "-U3"],
            |s, result| {
                let diff = match result {
                    Ok(diff) => diff,
                    Err(err) => {
                        notice(s, NoticeKind::Error, format!("Git diff failed: {err}"));
                        return;
                    }
                };
                if diff.trim().is_empty() {
                    notice(
                        s,
                        NoticeKind::Error,
                        "Stage changes before asking for a commit message",
                    );
                    return;
                }
                if !s.task_workspace_is_current() {
                    notice(
                        s,
                        NoticeKind::Error,
                        "Staged changes finished after the workspace changed",
                    );
                    return;
                }
                if s.busy() {
                    notice(
                        s,
                        NoticeKind::Error,
                        "Stop the active turn before generating a commit message",
                    );
                    return;
                }
                if s.sessions.is_empty() {
                    s.new_session();
                }
                let index = s.active_index();
                let prompt = commit_message_prompt(&diff);
                if !s.start_chat(index, prompt) {
                    notice(
                        s,
                        NoticeKind::Error,
                        "Could not start the agent for the commit message",
                    );
                    return;
                }
                let message = s
                    .sessions
                    .get(index)
                    .map_or(0, |session| session.messages.len().saturating_sub(1));
                s.scm.ai_commit = Some(AiCommitPending {
                    session: index,
                    message,
                });
                notice(s, NoticeKind::Info, "Drafting a commit message…");
            },
        );
    }

    /// When the drafting turn ended well, fill the commit box with its reply. `true` when the
    /// pending request was handled this tick.
    pub(crate) fn scm_poll_ai_commit(&mut self) -> bool {
        if self.scm.ai_commit.is_none() || self.busy() {
            return false;
        }
        let Some(pending) = self.scm.ai_commit.take() else {
            return false;
        };
        let reply = self
            .sessions
            .get(pending.session)
            .and_then(|session| session.messages.get(pending.message));
        let Some(msg) = reply else {
            notice(
                self,
                NoticeKind::Error,
                "The agent reply is no longer available",
            );
            return true;
        };
        if msg.error || msg.text.trim().is_empty() {
            let detail = msg
                .text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("no reply")
                .trim();
            notice(
                self,
                NoticeKind::Error,
                format!(
                    "Commit message request failed: {}",
                    lumen_core::textutil::head(detail, 120)
                ),
            );
            return true;
        }
        let clean = commit_message_from_reply(&msg.text);
        if clean.is_empty() {
            notice(
                self,
                NoticeKind::Error,
                "The agent returned no commit message",
            );
            return true;
        }
        self.scm.message.set_text(&clean);
        notice(self, NoticeKind::Info, "Drafted a commit message");
        self.save();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_includes_the_staged_diff_and_asks_for_the_message_only() {
        let prompt = commit_message_prompt("diff --git a/a b/a\n+new line\n");
        assert!(prompt.contains("Staged diff:"));
        assert!(prompt.contains("+new line"));
        assert!(prompt.contains("only the commit message"));
    }

    #[test]
    fn reply_uses_the_fenced_block_when_present_and_the_text_otherwise() {
        assert_eq!(
            commit_message_from_reply("Here is the message:\n```\nfix: tidy retry\n```\nThanks"),
            "fix: tidy retry"
        );
        assert_eq!(
            commit_message_from_reply("  fix: tidy retry\n\nSecond paragraph.\n"),
            "fix: tidy retry\n\nSecond paragraph."
        );
    }
}
