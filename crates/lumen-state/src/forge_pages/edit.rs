//! Editing the open pull/merge request or issue page: title and description, labels, assignees,
//! requested reviewers, reactions, and a title and description drafted by the active agent from
//! the request's diff (the same path as the commit message). Every host call goes through
//! [`State::spawn_task`]; the page reloads when a change lands.

use crate::forge_pages::ForgeUi;
use crate::git::secrets::{self, StopKind, Warnings};
use lumen_common::secrets::outgoing::Scan;
use lumen_common::secrets::scan::Leak;
use lumen_git::{Blocked, GitError};
use lumen_input::KeyInput;
use lumen_integrations::forge::{
    ForgeKind, ReactTarget, Reaction, TaskKind, forge_for_cwd, parse_remote,
};

use lumen_integrations::forge::pages::editor::{
    AiPrPending, PrEditField, PrEditScope, PrEditor, ReactSpot,
};

use crate::State;
use crate::composer_field::field::edit_field_key;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, display_arg, tr, tr_args};

/// Diff bytes handed to the agent.
pub(crate) const MAX_DIFF_BYTES: usize = 60_000;

/// The note id inside a GitLab comment link (`...#note_42`).
fn note_id(url: &str) -> String {
    url.rsplit_once("#note_")
        .map(|(_, id)| id.chars().take_while(char::is_ascii_digit).collect())
        .unwrap_or_default()
}

/// The prompt that asks the agent for a title and description of the change in `diff`.
pub(crate) fn ai_pr_prompt(
    title: &str,
    body: &str,
    diff: &str,
    conventional: bool,
    hint: &str,
) -> String {
    let mut prompt = String::from(
        "Write a pull request title and description for the changes below.\n\
         Reply with the title on the first line, then a blank line, then the description in Markdown: \
         a short summary and the notable changes. Use only what the diff and the current text show. \
         Reply with only the title and the description, no commentary.",
    );
    if conventional {
        prompt.push_str("\nStart the title with a Conventional Commits type such as feat, fix, docs, refactor, test or chore, optionally followed by a scope in parentheses and a colon.");
    }
    let hint = hint.trim();
    if !hint.is_empty() {
        prompt.push_str("\nAlso follow these instructions: ");
        prompt.push_str(hint);
    }
    if !title.trim().is_empty() {
        prompt.push_str(&format!("\n\nCurrent title: {}", title.trim()));
    }
    if !body.trim().is_empty() {
        prompt.push_str(&format!("\n\nCurrent description:\n{}", body.trim()));
    }
    prompt.push_str("\n\nDiff:\n");
    // Keys and webhook addresses are not for the model.
    prompt.push_str(&lumen_common::secrets::scan::redact_certain(
        diff,
        "[REDACTED]",
    ));
    prompt
}

/// The title and description in an agent reply: the first non-empty line is the title (a leading
/// `#` or `Title:` is dropped), the rest is the description.
pub(crate) fn parse_ai_pr_reply(reply: &str) -> Option<(String, String)> {
    let clean = crate::git::commit_message_from_reply(reply);
    let mut lines = clean.lines().skip_while(|line| line.trim().is_empty());
    let first = lines.next()?;
    let title = first
        .trim()
        .trim_start_matches('#')
        .trim()
        .trim_start_matches("Title:")
        .trim_start_matches("title:")
        .trim()
        .trim_matches('`')
        .trim();
    if title.is_empty() {
        return None;
    }
    let rest: Vec<&str> = lines.collect();
    let body = rest.join("\n");
    let body = body.trim();
    let body = body
        .strip_prefix("Description:")
        .map_or(body, str::trim_start)
        .trim();
    Some((title.to_owned(), body.to_owned()))
}

/// The diff text of changed files, cut to [`MAX_DIFF_BYTES`].
fn diff_text(files: &[lumen_integrations::forge::PrFile]) -> String {
    let mut out = String::new();
    for file in files {
        if file.patch.is_empty() {
            continue;
        }
        let chunk = format!(
            "diff --git a/{0} b/{0}\n{1}\n",
            file.path,
            file.patch.trim_end()
        );
        if out.len() + chunk.len() > MAX_DIFF_BYTES {
            let mut room = MAX_DIFF_BYTES.saturating_sub(out.len());
            while room > 0 && !chunk.is_char_boundary(room) {
                room -= 1;
            }
            out.push_str(&chunk[..room]);
            break;
        }
        out.push_str(&chunk);
    }
    out
}

impl State {
    /// Whether `scope` can be edited: Bitbucket takes no people or labels, Azure no people.
    pub fn forge_pr_scope_editable(&self, scope: PrEditScope) -> bool {
        self.forge.forge_pr_scope_editable(scope)
    }

    /// Whether the open page takes reactions (GitHub and GitLab).
    pub fn forge_pr_react_supported(&self) -> bool {
        self.forge.forge_pr_react_supported()
    }

    /// The open editor, if any.
    pub fn forge_pr_editor(&self) -> Option<&PrEditor> {
        self.forge.forge_pr_editor()
    }

    /// Open an editor for `scope` (a second press on the same scope closes it).
    pub fn pr_edit_open(&mut self, scope: PrEditScope) {
        self.forge.pr_edit_open(scope)
    }

    /// Close the editor without saving.
    pub fn pr_edit_cancel(&mut self) {
        self.forge.pr_edit_cancel()
    }

    /// Move typing to `field`.
    pub fn pr_edit_focus(&mut self, field: PrEditField) {
        self.forge.pr_edit_focus(field)
    }

    /// Send the editor's changes to the host.
    pub fn pr_edit_save(&mut self) {
        self.pr_edit_save_with(Vec::new());
    }

    /// [`State::pr_edit_save`] with findings the user let through.
    fn pr_edit_save_with(&mut self, accepted: Vec<Leak>) {
        if self.forge.pr.action.is_some() {
            return;
        }
        let Some(editor) = self.forge.pr.editor.as_ref() else {
            return;
        };
        let Some(detail) = self.forge.pr.detail.as_ref() else {
            return;
        };
        let edit = match editor.changes(detail) {
            Ok(edit) => edit,
            Err(key) => {
                self.forge.pr.fail(tr(key));
                return;
            }
        };
        let selector = self.forge.pr.selector.trim().to_owned();
        if selector.is_empty() {
            return;
        }
        self.forge.pr.action = Some(tr("git.forge.pr.edit.saving"));
        self.forge.pr.action_error = None;
        let cwd = self.ws.cwd.clone();
        let kind = self.forge.pr.kind;
        let task_selector = selector.clone();
        self.spawn_task(
            "forge edit",
            move || -> Result<Result<String, String>, Box<Blocked>> {
                let mut found = Scan::default();
                secrets::add_request_text(
                    &mut found,
                    edit.title.as_deref().unwrap_or_default(),
                    edit.body.as_deref().unwrap_or_default(),
                );
                let mut warnings = Warnings::default();
                if let Err(GitError::Secrets(blocked)) =
                    secrets::judge(found, &accepted, true, &mut warnings)
                {
                    return Err(blocked);
                }
                Ok(forge_for_cwd(&cwd)
                    .and_then(|forge| forge.edit(&cwd, &task_selector, kind, &edit)))
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != selector {
                    return;
                }
                let result = result.unwrap_or_else(|blocked| {
                    let text = GitError::Secrets(blocked.clone()).to_string();
                    s.open_secret_stop(StopKind::PullRequestEdit, blocked.leaks, |s, leaks| {
                        s.pr_edit_save_with(leaks);
                    });
                    Err(text)
                });
                match result {
                    Ok(_) => {
                        s.forge.pr.editor = None;
                        s.forge.pr.action_error = None;
                        s.status = StatusMessage::info(tr("git.forge.pr.edit.saved"));
                        s.reload_forge_pr();
                    }
                    Err(err) => {
                        s.forge.pr.fail(err.clone());
                        s.status = StatusMessage::error(tr_args(
                            "git.forge.pr.action_failed",
                            &[("err", Arg::Str(&display_arg(&err)))],
                        ));
                    }
                }
            },
        );
    }

    /// Typing in the editor. True when the key was ours.
    pub(super) fn pr_edit_key(&mut self, key: &KeyInput) -> bool {
        let Some(editor) = self.forge.pr.editor.as_mut() else {
            return false;
        };
        match key {
            KeyInput::Escape => {
                self.pr_edit_cancel();
                return true;
            }
            KeyInput::Tab => editor.cycle(false),
            KeyInput::BackTab => editor.cycle(true),
            KeyInput::Enter | KeyInput::Newline => {
                if editor.focus == PrEditField::Body {
                    editor.body.insert_newline();
                } else if matches!(key, KeyInput::Enter) {
                    self.pr_edit_save();
                }
            }
            KeyInput::Copy => {
                if let Some(text) = editor.focused().copy().map(str::to_owned) {
                    self.copy_text(&text, "selection");
                }
            }
            KeyInput::Cut => {
                if let Some(text) = editor.focused_mut().cut() {
                    self.copy_text(&text, "selection");
                }
            }
            KeyInput::Paste => {}
            other => return edit_field_key(editor.focused_mut(), other),
        }
        true
    }

    /// Ask the active agent for a title and description of the open pull request from its diff.
    pub fn pr_edit_generate(&mut self) {
        if self.forge.pr.kind != TaskKind::PullRequest
            || self
                .forge
                .pr
                .editor
                .as_ref()
                .is_none_or(|editor| editor.scope != PrEditScope::Description)
        {
            return;
        }
        if self.turn_is_here() {
            self.forge.pr.fail(tr("git.forge.pr.ai.busy"));
            return;
        }
        if self.forge.pr.ai.is_some() {
            self.forge.pr.fail(tr("git.forge.pr.ai.pending"));
            return;
        }
        let Some(number) = self
            .forge
            .pr
            .detail
            .as_ref()
            .map(|detail| detail.pr.number)
            .filter(|number| *number > 0)
        else {
            return;
        };
        self.forge.pr.action_error = None;
        self.forge.pr.action = Some(tr("git.forge.pr.ai.reading"));
        let selector = self.forge.pr.selector.clone();
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            "forge diff",
            move || -> Result<String, String> {
                let files = forge_for_cwd(&cwd)?.pr_files(&cwd, number)?;
                Ok(diff_text(&files))
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != selector {
                    return;
                }
                match result {
                    Ok(diff) => s.pr_edit_start_agent(&diff),
                    Err(err) => s.forge.pr.fail(err),
                }
            },
        );
    }

    fn pr_edit_start_agent(&mut self, diff: &str) {
        let Some(editor) = self.forge.pr.editor.as_ref() else {
            return;
        };
        if diff.trim().is_empty() {
            self.forge.pr.fail(tr("git.forge.pr.ai.no_changes"));
            return;
        }
        if self.turn_is_here() {
            self.forge.pr.fail(tr("git.forge.pr.ai.busy"));
            return;
        }
        let prompt = {
            let prefs = self.settings_ui().workflow();
            ai_pr_prompt(
                editor.title.text(),
                editor.body.text(),
                diff,
                prefs.commit_conventional(),
                &prefs.commit_hint,
            )
        };
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if !self.start_chat(index, prompt) {
            self.forge.pr.fail(tr("git.forge.pr.ai.start_failed"));
            return;
        }
        let message = self
            .chats
            .sessions
            .get(index)
            .map_or(0, |session| session.messages.len().saturating_sub(1));
        self.forge.pr.ai = Some(AiPrPending {
            session: self.active_session_id(),
            message,
        });
        self.forge.pr.action = Some(tr("git.forge.pr.ai.drafting"));
    }

    /// Whether an agent turn is drafting the title and description.
    pub fn forge_pr_ai_pending(&self) -> bool {
        self.forge.forge_pr_ai_pending()
    }

    /// When the drafting turn ended, fill the editor with its reply. `true` when the pending
    /// request was handled this tick.
    pub(crate) fn forge_poll_ai_pr(&mut self) -> bool {
        if self
            .forge
            .pr
            .ai
            .as_ref()
            .is_none_or(|pending| self.chat.turn.busy_in(&pending.session))
        {
            return false;
        }
        let Some(pending) = self.forge.pr.ai.take() else {
            return false;
        };
        self.forge.pr.action = None;
        let reply = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == pending.session)
            .and_then(|session| session.messages.get(pending.message))
            .map(|msg| (msg.error, msg.text.clone()));
        let Some((error, text)) = reply else {
            self.forge
                .pr
                .fail(tr("state.msg.the_agent_reply_is_no_longer_available"));
            return true;
        };
        if error || text.trim().is_empty() {
            let fallback = tr("state.msg.no_reply");
            let detail = text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or(&fallback)
                .trim()
                .to_owned();
            let detail = lumen_core::textutil::head(&detail, 120).to_owned();
            self.forge.pr.fail(tr_args(
                "git.forge.pr.ai.failed",
                &[("detail", Arg::Str(&display_arg(&detail)))],
            ));
            return true;
        }
        let Some((title, body)) = parse_ai_pr_reply(&text) else {
            self.forge.pr.fail(tr("git.forge.pr.ai.no_reply"));
            return true;
        };
        if let Some(editor) = self.forge.pr.editor.as_mut() {
            editor.title.set_text(&title);
            editor.title.move_doc_end(false);
            editor.body.set_text(&body);
            editor.body.move_doc_end(false);
            self.status = StatusMessage::info(tr("git.forge.pr.ai.done"));
        }
        true
    }

    // ---- reactions -----------------------------------------------------------------------

    /// Show or hide the reaction picker of `spot`.
    pub fn pr_toggle_react_picker(&mut self, spot: ReactSpot) {
        self.forge.pr_toggle_react_picker(spot)
    }

    /// Toggle the viewer's reaction `content` on `spot`.
    pub fn pr_react(&mut self, spot: ReactSpot, content: &str) {
        self.forge.pr.react_picker = None;
        if !self.forge_pr_react_supported() || self.forge.pr.action.is_some() {
            return;
        }
        let Some(target) = self.forge.react_target(&spot) else {
            return;
        };
        self.forge.pr.action = Some(tr("git.forge.pr.react.working"));
        self.forge.pr.action_error = None;
        let selector = self.forge.pr.selector.clone();
        let cwd = self.ws.cwd.clone();
        let content = content.to_owned();
        self.spawn_task(
            "forge reaction",
            move || -> Result<String, String> {
                forge_for_cwd(&cwd)?.react(&cwd, &target, &content)
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != selector {
                    return;
                }
                match result {
                    Ok(_) => s.load_pr_reactions(),
                    Err(err) => {
                        s.forge.pr.fail(err.clone());
                        s.status = StatusMessage::error(tr_args(
                            "git.forge.pr.action_failed",
                            &[("err", Arg::Str(&display_arg(&err)))],
                        ));
                    }
                }
            },
        );
    }

    /// Read the reactions of the open request or issue and its comments.
    pub(super) fn load_pr_reactions(&mut self) {
        if !self.forge_pr_react_supported() {
            return;
        }
        let Some(number) = self
            .forge
            .pr
            .detail
            .as_ref()
            .map(|detail| detail.pr.number)
            .filter(|number| *number > 0)
        else {
            return;
        };
        let generation = self.forge.pr.generation;
        let kind = self.forge.pr.kind;
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            "forge reactions",
            move || -> Result<Vec<(String, Vec<Reaction>)>, String> {
                forge_for_cwd(&cwd)?.reactions(&cwd, kind, number)
            },
            move |s, result| {
                if s.forge.pr.generation != generation {
                    return;
                }
                // A failed read keeps what is shown; the next reload tries again.
                if let Ok(list) = result {
                    s.forge.pr.reactions = list;
                    s.forge.pr.reactions_loaded = true;
                    s.forge.merge_pr_reactions();
                }
            },
        );
    }
}

impl ForgeUi {
    /// Whether the open page can be edited.
    pub(crate) fn forge_pr_edit_supported(&self) -> bool {
        self.pr.source.is_empty() && self.forge_pr_caps().edit
    }

    /// Whether `scope` can be edited: Bitbucket takes no people or labels, Azure no people.
    pub(crate) fn forge_pr_scope_editable(&self, scope: PrEditScope) -> bool {
        self.forge_pr_edit_supported()
            && match self.forge_pr_host() {
                Some(ForgeKind::Bitbucket) => scope == PrEditScope::Description,
                Some(ForgeKind::AzureDevOps) => {
                    matches!(scope, PrEditScope::Description | PrEditScope::Labels)
                }
                _ => true,
            }
    }

    /// Whether the open page takes reactions (GitHub and GitLab).
    pub(crate) fn forge_pr_react_supported(&self) -> bool {
        self.pr.source.is_empty() && self.forge_pr_cli_host()
    }

    /// The open editor, if any.
    pub(crate) fn forge_pr_editor(&self) -> Option<&PrEditor> {
        self.pr.editor.as_ref()
    }

    /// Open an editor for `scope` (a second press on the same scope closes it).
    pub(crate) fn pr_edit_open(&mut self, scope: PrEditScope) {
        if self.pr.editor.as_ref().is_some_and(|e| e.scope == scope) {
            self.pr.editor = None;
            return;
        }
        if !self.forge_pr_scope_editable(scope) || self.pr.action.is_some() {
            return;
        }
        if scope == PrEditScope::Reviewers && self.pr.kind == TaskKind::Issue {
            return;
        }
        let Some(detail) = self.pr.detail.as_ref() else {
            return;
        };
        self.pr.editor = Some(PrEditor::new(scope, detail));
        self.pr.draft = None;
        self.pr.react_picker = None;
        self.pr.action_error = None;
    }

    /// Close the editor without saving.
    pub(crate) fn pr_edit_cancel(&mut self) {
        self.pr.editor = None;
        self.pr.action_error = None;
    }

    /// Move typing to `field`.
    pub(crate) fn pr_edit_focus(&mut self, field: PrEditField) {
        if let Some(editor) = self.pr.editor.as_mut() {
            let valid = match field {
                PrEditField::List => editor.scope != PrEditScope::Description,
                _ => editor.scope == PrEditScope::Description,
            };
            if valid {
                editor.focus = field;
            }
        }
    }

    /// Whether an agent turn is drafting the title and description.
    pub(crate) fn forge_pr_ai_pending(&self) -> bool {
        self.pr.ai.is_some()
    }

    /// Show or hide the reaction picker of `spot`.
    pub(crate) fn pr_toggle_react_picker(&mut self, spot: ReactSpot) {
        if !self.forge_pr_react_supported() {
            return;
        }
        if self.pr.react_picker.as_ref() == Some(&spot) {
            self.pr.react_picker = None;
        } else {
            self.pr.react_picker = Some(spot);
        }
    }

    fn react_target(&self, spot: &ReactSpot) -> Option<ReactTarget> {
        let page = &self.pr;
        let detail = page.detail.as_ref()?;
        let gitlab = parse_remote(&detail.pr.url)?.kind == ForgeKind::GitLab;
        let (url, id) = match spot {
            ReactSpot::Body => (detail.pr.url.clone(), String::new()),
            ReactSpot::Comment(index) => {
                let comment = detail.comments.get(*index)?;
                let id = if gitlab {
                    note_id(&comment.url)
                } else {
                    String::new()
                };
                if comment.url.is_empty() && id.is_empty() {
                    return None;
                }
                (comment.url.clone(), id)
            }
            ReactSpot::Thread(comment_id) => {
                let comment = page
                    .threads
                    .iter()
                    .flat_map(|thread| thread.comments.iter())
                    .find(|comment| comment.id == *comment_id)?;
                (comment.url.clone(), comment.id.clone())
            }
        };
        Some(ReactTarget {
            kind: page.kind,
            number: detail.pr.number,
            url,
            id,
        })
    }

    /// Put the reactions read from the host on the description, comments and thread comments.
    pub(super) fn merge_pr_reactions(&mut self) {
        let page = &mut self.pr;
        if !page.reactions_loaded {
            return;
        }
        let list = std::mem::take(&mut page.reactions);
        let find = |url: &str| -> Vec<Reaction> {
            if url.is_empty() {
                return Vec::new();
            }
            list.iter()
                .find(|(key, _)| key == url)
                .map(|(_, reactions)| reactions.clone())
                .unwrap_or_default()
        };
        if let Some(detail) = page.detail.as_mut() {
            page.body_reactions = find(&detail.pr.url);
            for comment in &mut detail.comments {
                comment.reactions = find(&comment.url);
            }
        }
        for thread in &mut page.threads {
            for comment in &mut thread.comments {
                let anchor = format!("#note_{}", comment.id);
                let mut found = find(&comment.url);
                if found.is_empty()
                    && !comment.id.is_empty()
                    && let Some((_, reactions)) =
                        list.iter().find(|(key, _)| key.ends_with(&anchor))
                {
                    found = reactions.clone();
                }
                comment.reactions = found;
            }
        }
        page.reactions = list;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_reply_splits_into_title_and_description() {
        assert_eq!(
            parse_ai_pr_reply("Title: Fix the retry loop\n\n## Summary\n- retries once\n"),
            Some((
                "Fix the retry loop".to_owned(),
                "## Summary\n- retries once".to_owned()
            ))
        );
        assert_eq!(
            parse_ai_pr_reply("```\nfeat: add edit\n\nBody text\n```"),
            Some(("feat: add edit".to_owned(), "Body text".to_owned()))
        );
        assert_eq!(parse_ai_pr_reply("  \n"), None);
        assert_eq!(
            parse_ai_pr_reply("Only a title"),
            Some(("Only a title".to_owned(), String::new()))
        );
    }

    #[test]
    fn prompt_carries_the_diff_and_the_settings() {
        let prompt = ai_pr_prompt("T", "B", "diff --git a/x b/x\n+y\n", true, " be brief ");
        assert!(prompt.contains("Conventional Commits"));
        assert!(prompt.contains("be brief"));
        assert!(prompt.contains("Current title: T"));
        assert!(prompt.ends_with("+y\n"));
    }

    #[test]
    fn diff_text_skips_binary_files_and_respects_the_cap() {
        let file = |path: &str, patch: &str| lumen_integrations::forge::PrFile {
            path: path.to_owned(),
            patch: patch.to_owned(),
            ..lumen_integrations::forge::PrFile::default()
        };
        let text = diff_text(&[file("a.rs", "@@ -1 +1 @@\n+x"), file("img.png", "")]);
        assert!(text.contains("diff --git a/a.rs b/a.rs"));
        assert!(!text.contains("img.png"));
        let big = "x".repeat(MAX_DIFF_BYTES * 2);
        assert!(diff_text(&[file("big", &big)]).len() <= MAX_DIFF_BYTES);
    }

    #[test]
    fn gitlab_note_ids_come_from_the_anchor() {
        assert_eq!(note_id("https://h/g/p/-/merge_requests/4#note_77"), "77");
        assert_eq!(note_id("https://h/g/p/-/merge_requests/4"), "");
    }
}
