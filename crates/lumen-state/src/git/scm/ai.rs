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
#[cfg(test)]
fn commit_message_prompt(diff: &str) -> String {
    commit_message_prompt_with(diff, false, "")
}

/// [`commit_message_prompt`] with the Settings choices: Conventional Commits subject lines and
/// extra instructions of the user.
fn commit_message_prompt_with(diff: &str, conventional: bool, hint: &str) -> String {
    let mut prompt = commit_message_prompt_plain(diff);
    let mut extra = String::new();
    if conventional {
        extra.push_str("\nStart the subject with a Conventional Commits type such as feat, fix, docs, refactor, test or chore, optionally followed by a scope in parentheses and a colon.");
    }
    let hint = hint.trim();
    if !hint.is_empty() {
        extra.push_str("\nAlso follow these instructions: ");
        extra.push_str(hint);
    }
    if !extra.is_empty() {
        prompt = prompt.replacen("\n\nStaged diff:", &format!("{extra}\n\nStaged diff:"), 1);
    }
    prompt
}

fn staged_diff_body(diff: &str) -> String {
    if diff.len() > MAX_DIFF_BYTES {
        let mut cut = MAX_DIFF_BYTES;
        while cut > 0 && !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("{}…[diff truncated]", &diff[..cut])
    } else {
        diff.to_owned()
    }
}

fn commit_message_prompt_plain(diff: &str) -> String {
    let body = staged_diff_body(diff);
    format!(
        "Write a concise Git commit message for the staged changes below. Use the imperative mood, a subject line of at most 72 characters, and an optional body separated by a blank line. Reply with only the commit message, without code fences or commentary.\n\nStaged diff:\n{body}"
    )
}

/// Prompt with the Settings choices, including a custom prompt template that may use `{diff}`.
fn commit_message_prompt_full(diff: &str, conventional: bool, hint: &str, custom: &str) -> String {
    let custom = custom.trim();
    if custom.is_empty() {
        return commit_message_prompt_with(diff, conventional, hint);
    }
    let body = staged_diff_body(diff);
    let mut prompt = if custom.contains("{diff}") {
        custom.replace("{diff}", &body)
    } else {
        format!("{custom}\n\nStaged diff:\n{body}")
    };
    let mut extra = String::new();
    if conventional {
        extra.push_str("\nStart the subject with a Conventional Commits type such as feat, fix, docs, refactor, test or chore, optionally followed by a scope in parentheses and a colon.");
    }
    let hint = hint.trim();
    if !hint.is_empty() {
        extra.push_str("\nAlso follow these instructions: ");
        extra.push_str(hint);
    }
    if !extra.is_empty() {
        if prompt.contains("\n\nStaged diff:") {
            prompt = prompt.replacen("\n\nStaged diff:", &format!("{extra}\n\nStaged diff:"), 1);
        } else {
            prompt.push_str(&extra);
        }
    }
    prompt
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
                crate::i18n::tr(
                    "state.msg.stop_the_active_turn_before_generating_a_commit_message",
                ),
            );
            return;
        }
        if self.scm.ai_commit.is_some() {
            notice(
                self,
                NoticeKind::Error,
                crate::i18n::tr("state.msg.a_commit_message_is_already_being_drafted"),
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
                crate::i18n::tr("state.msg.stage_changes_before_asking_for_a_commit_message"),
            );
            return;
        }
        self.scm.notice = Some(ScmNotice {
            kind: NoticeKind::Info,
            text: crate::i18n::tr("state.msg.reading_staged_changes"),
        });
        self.git_task(
            &["diff", "--cached", "--no-color", "--no-ext-diff", "-U3"],
            |s, result| {
                let diff = match result {
                    Ok(diff) => diff,
                    Err(err) => {
                        notice(
                            s,
                            NoticeKind::Error,
                            crate::i18n::tr_args(
                                "state.msg.git_diff_failed_err",
                                &[(
                                    "err",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                                )],
                            ),
                        );
                        return;
                    }
                };
                if diff.trim().is_empty() {
                    notice(
                        s,
                        NoticeKind::Error,
                        crate::i18n::tr(
                            "state.msg.stage_changes_before_asking_for_a_commit_message",
                        ),
                    );
                    return;
                }
                if !s.task_workspace_is_current() {
                    notice(
                        s,
                        NoticeKind::Error,
                        crate::i18n::tr(
                            "state.msg.staged_changes_finished_after_the_workspace_changed",
                        ),
                    );
                    return;
                }
                if s.busy() {
                    notice(
                        s,
                        NoticeKind::Error,
                        crate::i18n::tr(
                            "state.msg.stop_the_active_turn_before_generating_a_commit_message",
                        ),
                    );
                    return;
                }
                if s.sessions.is_empty() {
                    s.new_session();
                }
                let index = s.active_index();
                let prompt = {
                    let prefs = s.settings_ui().workflow();
                    commit_message_prompt_full(
                        &diff,
                        prefs.commit_conventional(),
                        &prefs.commit_hint,
                        &prefs.commit_prompt,
                    )
                };
                if !s.start_chat(index, prompt) {
                    notice(
                        s,
                        NoticeKind::Error,
                        crate::i18n::tr(
                            "state.msg.could_not_start_the_agent_for_the_commit_message",
                        ),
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
                notice(s, NoticeKind::Info, crate::i18n::tr("scm.drafting"));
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
                crate::i18n::tr("state.msg.the_agent_reply_is_no_longer_available"),
            );
            return true;
        };
        if msg.error || msg.text.trim().is_empty() {
            let fallback = crate::i18n::tr("state.msg.no_reply");
            let detail = msg
                .text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or(&fallback)
                .trim();
            notice(
                self,
                NoticeKind::Error,
                crate::i18n::tr_args(
                    "state.msg.commit_message_request_failed_detail",
                    &[(
                        "detail",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(
                            &(lumen_core::textutil::head(detail, 120)),
                        )),
                    )],
                ),
            );
            return true;
        }
        let clean = commit_message_from_reply(&msg.text);
        if clean.is_empty() {
            notice(
                self,
                NoticeKind::Error,
                crate::i18n::tr("state.msg.the_agent_returned_no_commit_message"),
            );
            return true;
        }
        self.scm.message.set_text(&clean);
        notice(
            self,
            NoticeKind::Info,
            crate::i18n::tr("state.msg.drafted_a_commit_message"),
        );
        self.save();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_shape_the_commit_prompt() {
        let prompt = commit_message_prompt_with("+x\n", true, " mention the ticket ");
        assert!(prompt.contains("Conventional Commits type"));
        assert!(prompt.contains("follow these instructions: mention the ticket"));
        assert!(
            prompt.find("Conventional").unwrap_or(usize::MAX)
                < prompt.find("Staged diff:").unwrap_or(0)
        );
        assert_eq!(
            commit_message_prompt_with("+x\n", false, ""),
            commit_message_prompt("+x\n")
        );
    }

    #[test]
    fn custom_commit_prompt_replaces_the_template_and_keeps_the_diff() {
        let with_var =
            commit_message_prompt_full("+x\n", true, "ticket 7", "Use {diff} carefully.");
        assert!(with_var.starts_with("Use "));
        assert!(with_var.contains("+x"));
        assert!(with_var.contains("Conventional Commits type"));
        assert!(with_var.contains("ticket 7"));
        let appended = commit_message_prompt_full("+y\n", false, "", "Summarise tersely.");
        assert!(appended.contains("Summarise tersely."));
        assert!(appended.contains("Staged diff:"));
        assert!(appended.contains("+y"));
        assert_eq!(
            commit_message_prompt_full("+x\n", false, "", ""),
            commit_message_prompt("+x\n")
        );
    }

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
