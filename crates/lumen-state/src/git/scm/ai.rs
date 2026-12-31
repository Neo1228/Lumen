//! AI commit message: the staged diff goes to the active agent as a prompt and the reply fills
//! the commit box when the turn ends.

use super::{NoticeKind, ScmNotice};
use crate::State;
use crate::chat_compact::SummaryOutcome;
use crate::status::StatusMessage;
use lumen_common::secrets::scan::redact_certain;
use lumen_git::scm::ScmArea;
use lumen_provider::{ChatMessage, ChatRequest, HarnessMode, Role};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const COMMIT_SYSTEM_PROMPT: &str = "You write git commit messages. Reply with the message only.";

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

/// The diff as the model sees it: keys and webhook addresses removed, then capped.
fn staged_diff_body(diff: &str) -> String {
    // Redact past the cap first, so a key cut in half by it is still recognised.
    let head = lumen_core::textutil::head(diff, MAX_DIFF_BYTES + 4096);
    let shown = redact_certain(head, "[REDACTED]");
    if diff.len() > MAX_DIFF_BYTES {
        let cut = lumen_core::textutil::head(&shown, MAX_DIFF_BYTES);
        format!("{cut}…[diff truncated]")
    } else {
        shown.into_owned()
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
pub(crate) fn commit_message_from_reply(reply: &str) -> String {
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
        if self.turn_is_here() {
            notice(
                self,
                NoticeKind::Error,
                lumen_i18n::tr("state.msg.stop_the_active_turn_before_generating_a_commit_message"),
            );
            return;
        }
        if self.scm.ai_commit {
            notice(
                self,
                NoticeKind::Error,
                lumen_i18n::tr("state.msg.a_commit_message_is_already_being_drafted"),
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
                lumen_i18n::tr("state.msg.stage_changes_before_asking_for_a_commit_message"),
            );
            return;
        }
        self.scm.notice = Some(ScmNotice {
            kind: NoticeKind::Info,
            text: lumen_i18n::tr("state.msg.reading_staged_changes"),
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
                            lumen_i18n::tr_args(
                                "state.msg.git_diff_failed_err",
                                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                            ),
                        );
                        return;
                    }
                };
                if diff.trim().is_empty() {
                    notice(
                        s,
                        NoticeKind::Error,
                        lumen_i18n::tr(
                            "state.msg.stage_changes_before_asking_for_a_commit_message",
                        ),
                    );
                    return;
                }
                if !s.task_workspace_is_current() {
                    notice(
                        s,
                        NoticeKind::Error,
                        lumen_i18n::tr(
                            "state.msg.staged_changes_finished_after_the_workspace_changed",
                        ),
                    );
                    return;
                }
                if s.turn_is_here() {
                    notice(
                        s,
                        NoticeKind::Error,
                        lumen_i18n::tr(
                            "state.msg.stop_the_active_turn_before_generating_a_commit_message",
                        ),
                    );
                    return;
                }
                let prompt = {
                    let prefs = s.settings_ui().workflow();
                    commit_message_prompt_full(
                        &diff,
                        prefs.commit_conventional(),
                        &prefs.commit_hint,
                        &prefs.commit_prompt,
                    )
                };
                if !s.start_commit_draft(prompt) {
                    notice(
                        s,
                        NoticeKind::Error,
                        lumen_i18n::tr(
                            "state.msg.could_not_start_the_agent_for_the_commit_message",
                        ),
                    );
                    return;
                }
                notice(s, NoticeKind::Info, lumen_i18n::tr("scm.drafting"));
            },
        );
    }

    /// Ask the active model for a message on the side: no chat history, no tools and nothing
    /// added to the transcript. `false` when no model can be asked.
    pub(crate) fn start_commit_draft(&mut self, prompt: String) -> bool {
        let Some(spec) = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
            .filter(|spec| spec.available)
            .cloned()
        else {
            return false;
        };
        let request = ChatRequest {
            provider: spec.provider,
            model: spec.id,
            effort: self.models.effort,
            mode: HarnessMode::Plan,
            cwd: self.ws.cwd.clone(),
            extra_roots: Vec::new(),
            system: COMMIT_SYSTEM_PROMPT.to_owned(),
            messages: vec![ChatMessage {
                role: Role::User,
                content: prompt,
                images: Vec::new(),
                rounds: Vec::new(),
            }],
            cancel: Arc::new(AtomicBool::new(false)),
            approval: None,
            mcp_servers: Vec::new(),
            budget: Default::default(),
            agent_session: None,
            diagnostics: None,
            side: true,
            env: Default::default(),
        };
        let side = self.routed_on(crate::RoutedWork::Side, &request.provider);
        let providers = Arc::clone(&self.models.providers);
        self.scm.ai_commit = true;
        self.spawn_task(
            lumen_i18n::tr("scm.drafting"),
            move || {
                crate::chat_compact::summarize_routed(&providers, &request, side.as_deref(), None)
            },
            |state, result| state.finish_commit_draft(result),
        );
        true
    }

    /// Fill the commit box with the drafted message.
    fn finish_commit_draft(&mut self, result: Result<SummaryOutcome, String>) {
        if !std::mem::take(&mut self.scm.ai_commit) {
            return;
        }
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(detail) => {
                let line = detail.lines().next().unwrap_or_default();
                notice(
                    self,
                    NoticeKind::Error,
                    lumen_i18n::tr_args(
                        "state.msg.commit_message_request_failed_detail",
                        &[(
                            "detail",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                                &(lumen_core::textutil::head(line, 120)),
                            )),
                        )],
                    ),
                );
                return;
            }
        };
        self.count_spend(
            outcome.input_tokens.saturating_add(outcome.output_tokens),
            outcome.cost_usd,
        );
        let chat = self.active_session_id();
        self.record_side_spend(&chat, "commit_message", &outcome);
        let clean = commit_message_from_reply(&outcome.text);
        if clean.is_empty() {
            notice(
                self,
                NoticeKind::Error,
                lumen_i18n::tr("state.msg.the_agent_returned_no_commit_message"),
            );
            return;
        }
        self.scm.message.set_text(&clean);
        notice(
            self,
            NoticeKind::Info,
            lumen_i18n::tr("state.msg.drafted_a_commit_message"),
        );
        self.save();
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
