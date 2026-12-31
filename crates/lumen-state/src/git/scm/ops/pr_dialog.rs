//! The pull-request dialog: title, body, draft flag and reviewers, with a description generated
//! from the branch's commits and changed files. Creating pushes the branch when it is not
//! published and then runs the forge's CLI, or calls its API for
//! Bitbucket, Gitea and Azure DevOps.

use std::path::Path;
use std::time::Duration;

use lumen_integrations::forge::{ForgeKind, PrCreate, forge_for_cwd};

use crate::State;
use crate::forge_pages::edit::{MAX_DIFF_BYTES, ai_pr_prompt, parse_ai_pr_reply};
use crate::git::scm::history::DepthRead;
use crate::git::secrets::{self, StopKind, Warnings};
use crate::status::StatusMessage;
use lumen_common::proc::shell_word;
use lumen_common::secrets::outgoing::{Outgoing, Scan};
use lumen_common::secrets::scan::Leak;
use lumen_git::GitError;
use lumen_git::scm::ScmArea;
use lumen_git::scm::git_text;
use lumen_git::scm::history::{PrDialog, PrField};
use lumen_i18n::tr;

/// Files named in a generated description before it says "and N more".
const BODY_FILES: usize = 20;
/// Commits named in a generated description.
const BODY_COMMITS: usize = 30;

/// Where GitHub, Gitea and GitLab look for the request template, relative to the repository.
const TEMPLATE_PATHS: [&str; 7] = [
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "pull_request_template.md",
    "PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
    ".gitea/pull_request_template.md",
    ".gitlab/merge_request_templates/Default.md",
];
/// Larger files are not offered as a description.
const TEMPLATE_MAX_BYTES: u64 = 64 * 1024;

/// The repository's request template, when it has a readable one.
fn review_template(root: &Path) -> Option<String> {
    TEMPLATE_PATHS.iter().find_map(|name| {
        let path = root.join(name);
        // A link could point outside the repository; only plain files count.
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > TEMPLATE_MAX_BYTES {
            return None;
        }
        let text = std::fs::read_to_string(path).ok()?;
        (!text.trim().is_empty()).then_some(text)
    })
}

/// A title from a branch name: `fix/login-bug` reads `Fix login bug`.
pub(crate) fn title_from_branch(branch: &str) -> String {
    let words: Vec<&str> = branch
        .split(['/', '-', '_'])
        .filter(|w| !w.is_empty())
        .collect();
    let mut title = words.join(" ");
    if let Some(first) = title.get(..1) {
        let upper = first.to_uppercase();
        title.replace_range(..1, &upper);
    }
    title
}

/// The generated title and body for `commits` (subjects, newest first) and changed `files`.
pub(crate) fn generate(branch: &str, commits: &[String], files: &[String]) -> (String, String) {
    let title = match commits {
        [only] => only.clone(),
        [] => title_from_branch(branch),
        _ => {
            let from_branch = title_from_branch(branch);
            if from_branch.is_empty() {
                commits.last().cloned().unwrap_or_default()
            } else {
                from_branch
            }
        }
    };
    let mut body = String::new();
    if !commits.is_empty() {
        body.push_str("## Summary\n\n");
        for subject in commits.iter().rev().take(BODY_COMMITS) {
            body.push_str(&format!("- {subject}\n"));
        }
        if commits.len() > BODY_COMMITS {
            body.push_str(&format!(
                "- and {} more commits\n",
                commits.len() - BODY_COMMITS
            ));
        }
    }
    if !files.is_empty() {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str("## Changes\n\n");
        for file in files.iter().take(BODY_FILES) {
            body.push_str(&format!("- `{file}`\n"));
        }
        if files.len() > BODY_FILES {
            body.push_str(&format!("- and {} more files\n", files.len() - BODY_FILES));
        }
    }
    (title, body.trim_end().to_owned())
}

/// The CLI command that creates the request.
pub(crate) fn create_command(
    gitlab: bool,
    title: &str,
    body: &str,
    base: &str,
    draft: bool,
    reviewers: &[String],
) -> String {
    let mut cmd = if gitlab {
        format!(
            "glab mr create --yes --title {} --description {} --target-branch {}",
            shell_word(title),
            shell_word(body),
            shell_word(base)
        )
    } else {
        format!(
            "gh pr create --title {} --body {} --base {}",
            shell_word(title),
            shell_word(body),
            shell_word(base)
        )
    };
    if draft {
        cmd.push_str(" --draft");
    }
    if !reviewers.is_empty() {
        cmd.push_str(&format!(" --reviewer {}", shell_word(&reviewers.join(","))));
    }
    cmd
}

/// How the dialog creates the request on a host.
#[derive(Debug)]
pub(crate) enum CreateRoute {
    /// The forge's REST API.
    Rest(PrCreate),
    /// A `gh` or `glab` command line.
    Cli(String),
}

/// Pick the route for `kind`. Hosts whose API takes no reviewers refuse them here, before
/// anything is pushed.
pub(crate) fn create_route(kind: Option<ForgeKind>, new: PrCreate) -> Result<CreateRoute, String> {
    match kind {
        Some(ForgeKind::Bitbucket | ForgeKind::AzureDevOps) if !new.reviewers.is_empty() => {
            Err(tr("git.pr.reviewers_unsupported"))
        }
        Some(ForgeKind::Bitbucket | ForgeKind::AzureDevOps | ForgeKind::Gitea) => {
            Ok(CreateRoute::Rest(new))
        }
        _ => Ok(CreateRoute::Cli(create_command(
            kind == Some(ForgeKind::GitLab),
            &new.title,
            &new.body,
            new.base.as_deref().unwrap_or_default(),
            new.draft,
            &new.reviewers,
        ))),
    }
}

/// `a, b  c` as `[a, b, c]`, without leading `@`.
pub(crate) fn parse_reviewers(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .map(|r| r.trim().trim_start_matches('@'))
        .filter(|r| !r.is_empty())
        .map(str::to_owned)
        .collect()
}

fn read_pr_facts(
    root: &Path,
    base: &str,
    timeout: Duration,
) -> Result<(Vec<String>, Vec<String>), String> {
    let range = format!("{base}..HEAD");
    let commits = git_text(root, &["log", "--format=%s", "--no-color", &range], timeout)
        .map_err(|e| e.to_string())?;
    let sym = format!("{base}...HEAD");
    let files = git_text(root, &["diff", "--name-only", "--no-color", &sym], timeout)
        .map_err(|e| e.to_string())?;
    Ok((
        commits.lines().map(str::to_owned).collect(),
        files.lines().map(str::to_owned).collect(),
    ))
}

/// Push when needed, then create the request. Returns text holding its web address.
pub(crate) fn create_request(
    root: &Path,
    new: PrCreate,
    publish: Option<(String, bool)>,
    timeout: Duration,
) -> Result<String, String> {
    let forge = forge_for_cwd(root).ok();
    let route = create_route(forge.as_ref().map(|f| f.kind()), new)?;
    if let Some((remote, has_upstream)) = publish {
        let args: Vec<&str> = if has_upstream {
            vec!["push"]
        } else {
            vec!["push", "--set-upstream", &remote, "HEAD"]
        };
        git_text(root, &args, timeout).map_err(|e| e.to_string())?;
    }
    match (route, forge) {
        (CreateRoute::Rest(new), Some(forge)) => {
            forge.pr_create_with(root, &new).map(|item| item.url)
        }
        (CreateRoute::Cli(command), _) => {
            lumen_git::run_shell_in(root, &command, timeout).map_err(|e| e.to_string())
        }
        // A REST route is only picked for a detected forge.
        (CreateRoute::Rest(_), None) => Err(tr("git.pr.failed")),
    }
}

impl State {
    /// Open the dialog for the current branch against the comparison base.
    pub fn scm_pr_open(&mut self) {
        self.scm.menu = None;
        let Some(snapshot) = self.scm.snapshot.as_ref() else {
            return;
        };
        let Some(branch) = snapshot.branch.clone() else {
            self.status = StatusMessage::error(tr("git.pr.detached"));
            return;
        };
        let base = self
            .scm_base()
            .map(str::to_owned)
            .unwrap_or_else(|| "main".to_owned());
        // A remote base (`origin/main`) is the branch `main` for the request.
        let target = base
            .split_once('/')
            .filter(|(remote, _)| {
                self.scm
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.remote.as_deref())
                    .is_some_and(|r| r == *remote)
            })
            .map_or(base.clone(), |(_, rest)| rest.to_owned());
        self.scm.depth.pr = Some(PrDialog {
            title: title_from_branch(&branch),
            reviewers: String::new(),
            draft: self.pane_prefs().pr_draft,
            active: PrField::Title,
            base: target,
            base_open: false,
            commits: Vec::new(),
            files: Vec::new(),
            loaded: false,
            busy: false,
            error: None,
            created: None,
            generated: false,
            drafting: None,
        });
        self.scm.filter.set_text(&title_from_branch(&branch));
        self.scm.note.set_text("");
        let read_base = base;
        self.depth_spawn(move |root, t| DepthRead::PrFacts(read_pr_facts(root, &read_base, t)));
        self.scm_focus_field(crate::git::scm::ScmField::Filter);
    }

    pub(crate) fn apply_pr_facts(&mut self, result: Result<(Vec<String>, Vec<String>), String>) {
        let branch = self
            .scm
            .snapshot
            .as_ref()
            .and_then(|s| s.branch.clone())
            .unwrap_or_default();
        let generate_on_open = self.settings_ui().workflow().pr_generate_on_open;
        let template = self
            .settings_ui()
            .workflow()
            .pr_use_template
            .then(|| review_template(&self.scm_root()))
            .flatten();
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        match result {
            Ok((commits, files)) => {
                dialog.commits = commits;
                dialog.files = files;
                dialog.loaded = true;
            }
            Err(e) => dialog.error = Some(lumen_i18n::error_text::localize(&e)),
        }
        if !dialog.generated {
            dialog.generated = true;
            if let Some(template) = template
                && self.scm.note.text().is_empty()
            {
                self.scm.note.set_text(&template);
                return;
            }
            if !generate_on_open {
                return;
            }
            let (title, body) = generate(&branch, &dialog.commits, &dialog.files);
            // Do not overwrite what the user already typed.
            let untouched = self.scm.filter.text() == title_from_branch(&branch)
                && self.scm.note.text().is_empty();
            if untouched {
                let dialog = self.scm.depth.pr.as_mut();
                if let Some(dialog) = dialog {
                    dialog.title = title.clone();
                }
                if self
                    .scm
                    .depth
                    .pr
                    .as_ref()
                    .is_some_and(|d| d.active == PrField::Title)
                {
                    self.scm.filter.set_text(&title);
                }
                self.scm.note.set_text(&body);
            }
        }
    }

    /// Ask the agent to write the title and description from the branch's diff.
    pub fn scm_pr_draft_with_ai(&mut self) {
        if self.turn_is_here() {
            if let Some(dialog) = self.scm.depth.pr.as_mut() {
                dialog.error = Some(tr("git.forge.pr.ai.busy"));
            }
            return;
        }
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        if dialog.busy || dialog.drafting.is_some() || dialog.created.is_some() {
            return;
        }
        dialog.drafting = Some(None);
        dialog.error = None;
        let base = dialog.base.clone();
        // Compare against the local branch when there is one, else the remote's.
        let against = if self.scm.refs.contains(&base) {
            base
        } else {
            self.scm
                .snapshot
                .as_ref()
                .and_then(|s| s.remote.as_deref())
                .map_or_else(|| base.clone(), |remote| format!("{remote}/{base}"))
        };
        let root = self.scm_root();
        let timeout = crate::git::scm::remote_timeout(self.ws.shell_timeout);
        self.spawn_task(
            "pull request diff",
            move || {
                let range = format!("{against}...HEAD");
                git_text(&root, &["diff", "--no-color", &range], timeout)
                    .map(|diff| lumen_core::textutil::head(&diff, MAX_DIFF_BYTES).to_owned())
                    .map_err(|err| err.to_string())
            },
            |state, diff: Result<String, String>| state.scm_pr_start_draft(diff),
        );
    }

    fn scm_pr_start_draft(&mut self, diff: Result<String, String>) {
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        if dialog.drafting != Some(None) {
            return;
        }
        let diff = match diff {
            Ok(diff) if diff.trim().is_empty() => Err(tr("git.forge.pr.ai.no_changes")),
            Ok(diff) => Ok(diff),
            Err(err) => Err(lumen_i18n::error_text::localize(&err)),
        };
        let diff = match diff {
            Ok(diff) => diff,
            Err(message) => {
                dialog.drafting = None;
                dialog.error = Some(message);
                return;
            }
        };
        let (title, body) = self
            .pr_values()
            .map_or_else(Default::default, |v| (v.0, v.1));
        let prefs = self.settings_ui().workflow();
        let prompt = ai_pr_prompt(
            &title,
            &body,
            &diff,
            prefs.commit_conventional(),
            &prefs.commit_hint,
        );
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        let started = self.start_chat(index, prompt);
        let session = self.active_session_id();
        let message = self
            .chats
            .sessions
            .get(index)
            .map_or(0, |session| session.messages.len().saturating_sub(1));
        if let Some(dialog) = self.scm.depth.pr.as_mut() {
            dialog.drafting = started.then_some(Some((session, message)));
            if !started {
                dialog.error = Some(tr("git.forge.pr.ai.start_failed"));
            }
        }
    }

    /// Fill the dialog from the drafting turn once it ended. `true` when something changed.
    pub(crate) fn scm_poll_ai_pr(&mut self) -> bool {
        let Some(Some((session, message))) =
            self.scm.depth.pr.as_ref().and_then(|d| d.drafting.as_ref())
        else {
            return false;
        };
        let message = *message;
        if self.chat.turn.busy_in(session) {
            return false;
        }
        let reply = self
            .chats
            .sessions
            .iter()
            .find(|known| known.id == *session)
            .and_then(|session| session.messages.get(message))
            .filter(|msg| !msg.error)
            .and_then(|msg| parse_ai_pr_reply(&msg.text));
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return false;
        };
        dialog.drafting = None;
        let Some((title, body)) = reply else {
            dialog.error = Some(tr("git.forge.pr.ai.no_reply"));
            return true;
        };
        dialog.title = title.clone();
        let title_focused = dialog.active == PrField::Title;
        if title_focused {
            self.scm.filter.set_text(&title);
        }
        self.scm.note.set_text(&body);
        true
    }

    /// Regenerate the title and description from the branch.
    pub fn scm_pr_regenerate(&mut self) {
        let branch = self
            .scm
            .snapshot
            .as_ref()
            .and_then(|s| s.branch.clone())
            .unwrap_or_default();
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        let (title, body) = generate(&branch, &dialog.commits, &dialog.files);
        dialog.title = title.clone();
        let active = dialog.active;
        if active == PrField::Title {
            self.scm.filter.set_text(&title);
        }
        self.scm.note.set_text(&body);
    }

    /// Move the single-line field between title and reviewers.
    pub fn scm_pr_focus(&mut self, field: PrField) {
        let text = self.scm.filter.text().to_owned();
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        match field {
            PrField::Body => {
                self.scm_focus_field(crate::git::scm::ScmField::Note);
                return;
            }
            other if other == dialog.active => {}
            other => {
                match dialog.active {
                    PrField::Title => dialog.title = text,
                    PrField::Reviewers => dialog.reviewers = text,
                    PrField::Body => {}
                }
                dialog.active = other;
                let next = match other {
                    PrField::Title => dialog.title.clone(),
                    _ => dialog.reviewers.clone(),
                };
                self.scm.filter.set_text(&next);
            }
        }
        self.scm_focus_field(crate::git::scm::ScmField::Filter);
    }

    pub fn scm_pr_toggle_draft(&mut self) {
        if let Some(dialog) = self.scm.depth.pr.as_mut() {
            dialog.draft = !dialog.draft;
        }
    }

    pub fn scm_pr_cancel(&mut self) {
        if self.scm.depth.pr.take().is_some() {
            self.scm.filter.set_text("");
            self.scm.note.set_text("");
        }
    }

    /// The dialog's title and reviewers with the field's latest text folded in.
    fn pr_values(&self) -> Option<(String, String, Vec<String>)> {
        let dialog = self.scm.depth.pr.as_ref()?;
        let typed = self.scm.filter.text().to_owned();
        let (title, reviewers) = match dialog.active {
            PrField::Title => (typed, dialog.reviewers.clone()),
            _ => (dialog.title.clone(), typed),
        };
        Some((
            title.trim().to_owned(),
            self.scm.note.text().trim().to_owned(),
            parse_reviewers(&reviewers),
        ))
    }

    fn scm_conflict_count(&self) -> usize {
        self.scm
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.count(ScmArea::Conflicts))
    }

    /// Changed files the request would leave out because they are not committed.
    pub fn scm_pr_uncommitted(&self) -> usize {
        let Some(snapshot) = self.scm.snapshot.as_ref() else {
            return 0;
        };
        snapshot
            .entries
            .iter()
            .map(|entry| entry.path.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }

    /// Why the dialog cannot create the request yet.
    pub fn scm_pr_blocker(&self) -> Option<&'static str> {
        let dialog = self.scm.depth.pr.as_ref()?;
        if dialog.busy {
            return Some("git.pr.creating");
        }
        if dialog.created.is_some() {
            return Some("git.pr.created_already");
        }
        if self.scm_conflict_count() > 0 || self.scm_operation().is_some() {
            return Some("git.pr.conflicts");
        }
        if dialog.loaded && dialog.commits.is_empty() {
            return Some("git.pr.no_commits");
        }
        match self.pr_values() {
            Some((title, ..)) if title.is_empty() => Some("git.pr.title_empty"),
            _ => None,
        }
    }

    /// Create the request: push the branch when needed, then use the forge CLI or API.
    pub fn scm_pr_submit(&mut self) {
        self.scm_pr_submit_with(Vec::new());
    }

    /// [`State::scm_pr_submit`] with findings the user let through.
    fn scm_pr_submit_with(&mut self, accepted: Vec<Leak>) {
        if let Some(reason) = self.scm_pr_blocker() {
            self.status = StatusMessage::info(tr(reason));
            return;
        }
        let Some((title, body, reviewers)) = self.pr_values() else {
            return;
        };
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        dialog.busy = true;
        dialog.error = None;
        let (base, draft) = (dialog.base.clone(), dialog.draft);
        let publish = self.scm.snapshot.as_ref().and_then(|s| {
            let remote = s.remote.clone()?;
            (s.upstream.is_none() || s.ahead > 0).then_some((remote, s.upstream.is_some()))
        });
        let root = self.scm_root();
        let timeout = crate::git::scm::remote_timeout(self.ws.shell_timeout);
        let work_root = root;
        let new = PrCreate {
            title,
            body,
            base: Some(base),
            draft,
            reviewers,
        };
        self.spawn_task(
            "pull request",
            move || {
                let mut warnings = Warnings::default();
                // `create_request` names the remote only to publish a branch.
                let gated = match &publish {
                    Some((remote, has_upstream)) => secrets::read(
                        &work_root,
                        Outgoing::Push((!has_upstream).then_some(remote.as_str())),
                    ),
                    None => Ok(Scan::default()),
                }
                .and_then(|mut found| {
                    secrets::add_request_text(&mut found, &new.title, &new.body);
                    secrets::judge(found, &accepted, true, &mut warnings)
                });
                let result = match gated {
                    Err(GitError::Secrets(blocked)) => Err(blocked),
                    Err(err) => Ok(Err(err.to_string())),
                    Ok(()) => Ok(create_request(&work_root, new, publish, timeout)),
                };
                (result, warnings)
            },
            |s, (result, warnings)| match result {
                Ok(result) => {
                    s.scm_pr_finished(result);
                    if let Some(warning) = warnings.text() {
                        s.status = StatusMessage::info(warning);
                    }
                }
                Err(blocked) => {
                    let text = GitError::Secrets(blocked.clone()).to_string();
                    s.scm_pr_finished(Err(text));
                    s.open_secret_stop(StopKind::PullRequest, blocked.leaks, |s, leaks| {
                        s.scm_pr_submit_with(leaks);
                    });
                }
            },
        );
    }

    fn scm_pr_finished(&mut self, result: Result<String, String>) {
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        dialog.busy = false;
        match result {
            Ok(out) => {
                let url = out
                    .lines()
                    .rev()
                    .find(|l| l.trim_start().starts_with("http"))
                    .map_or_else(|| out.trim().to_owned(), |l| l.trim().to_owned());
                dialog.created = Some(url.clone());
                self.status = StatusMessage::success(tr("git.pr.created"));
                if self.settings_ui().workflow().pr_open_after_create && url.starts_with("http") {
                    (self.terms.term.link_opener)(&url);
                }
                self.scm_refresh_now();
            }
            Err(e) => {
                dialog.error = Some(lumen_i18n::error_text::localize(&e));
                self.status = StatusMessage::error(tr("git.pr.failed"));
            }
        }
    }

    /// Open or close the list of base branches.
    pub fn scm_pr_toggle_base(&mut self) {
        if let Some(dialog) = self.scm.depth.pr.as_mut()
            && !dialog.busy
            && dialog.created.is_none()
        {
            dialog.base_open = !dialog.base_open;
        }
    }

    /// Branch names the request can target: every known ref without its remote prefix.
    pub fn scm_pr_base_choices(&self) -> Vec<String> {
        let snapshot = self.scm.snapshot.as_ref();
        let remote = snapshot.and_then(|s| s.remote.as_deref());
        let branch = snapshot.and_then(|s| s.branch.as_deref());
        let mut out: Vec<String> = Vec::new();
        for name in &self.scm.refs {
            let short = name
                .split_once('/')
                .filter(|(prefix, _)| Some(*prefix) == remote)
                .map_or(name.as_str(), |(_, rest)| rest);
            if short != "HEAD" && Some(short) != branch && !out.iter().any(|seen| seen == short) {
                out.push(short.to_owned());
            }
        }
        out
    }

    /// Target `base` and re-read the commits and files against it.
    pub fn scm_pr_pick_base(&mut self, base: &str) {
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        dialog.base_open = false;
        dialog.base = base.to_owned();
        dialog.error = None;
        // Compare against the local branch when there is one, else the remote's.
        let read_base = if self.scm.refs.iter().any(|name| name == base) {
            base.to_owned()
        } else {
            self.scm
                .snapshot
                .as_ref()
                .and_then(|s| s.remote.as_deref())
                .map_or_else(|| base.to_owned(), |remote| format!("{remote}/{base}"))
        };
        self.depth_spawn(move |root, t| DepthRead::PrFacts(read_pr_facts(root, &read_base, t)));
    }

    /// Open the created request in the browser.
    pub fn scm_pr_open_url(&mut self) {
        let Some(url) = self.scm.depth.pr.as_ref().and_then(|d| d.created.clone()) else {
            return;
        };
        if url.starts_with("http") {
            (self.terms.term.link_opener)(&url);
        }
    }

    /// Copy the URL of the created request.
    pub fn scm_pr_copy_url(&mut self) {
        let Some(url) = self.scm.depth.pr.as_ref().and_then(|d| d.created.clone()) else {
            return;
        };
        self.status = StatusMessage::from(if self.clipboard_set(&url) {
            tr("git.pr.url_copied")
        } else {
            crate::status::copy_failed()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_from_branch_reads_as_a_sentence() {
        assert_eq!(title_from_branch("fix/login-bug"), "Fix login bug");
        assert_eq!(title_from_branch("main"), "Main");
    }

    #[test]
    fn one_commit_gives_its_subject_as_title() {
        let (title, body) = generate("topic", &["Add search".into()], &["a.rs".into()]);
        assert_eq!(title, "Add search");
        assert!(body.contains("## Summary\n\n- Add search"));
        assert!(body.contains("## Changes\n\n- `a.rs`"));
    }

    #[test]
    fn many_commits_list_oldest_first_and_cap_files() {
        let commits: Vec<String> = ["third", "second", "first"].map(String::from).to_vec();
        let files: Vec<String> = (0..25).map(|i| format!("f{i}.rs")).collect();
        let (title, body) = generate("feat/graph", &commits, &files);
        assert_eq!(title, "Feat graph");
        assert!(body.find("- first").unwrap() < body.find("- third").unwrap());
        assert!(body.contains("and 5 more files"));
    }

    #[test]
    fn command_carries_draft_and_reviewers_quoted() {
        let cmd = create_command(
            false,
            "A title",
            "line\nit's",
            "main",
            true,
            &["alice".into(), "bob".into()],
        );
        assert!(cmd.starts_with("gh pr create --title 'A title' --body "));
        assert!(cmd.contains("--base main"));
        assert!(cmd.ends_with("--draft --reviewer 'alice,bob'"));
        assert!(cmd.contains("'\\''"));
        let lab = create_command(true, "t", "b", "main", false, &[]);
        assert!(lab.starts_with("glab mr create --yes"));
        assert!(!lab.contains("--draft"));
    }

    #[test]
    fn hosted_remotes_use_the_api_not_a_cli() {
        let new = |reviewers: &[&str]| PrCreate {
            title: "t".into(),
            body: "b".into(),
            base: Some("main".into()),
            draft: true,
            reviewers: reviewers.iter().map(|r| (*r).to_owned()).collect(),
        };
        let gitea = create_route(Some(ForgeKind::Gitea), new(&["alice"]));
        assert!(matches!(gitea, Ok(CreateRoute::Rest(n)) if n.draft));
        assert!(create_route(Some(ForgeKind::Bitbucket), new(&["alice"])).is_err());
        let gh = create_route(Some(ForgeKind::GitHub), new(&[]));
        assert!(matches!(gh, Ok(CreateRoute::Cli(c)) if c.starts_with("gh pr create")));
    }

    #[test]
    fn reviewers_split_on_commas_and_spaces() {
        assert_eq!(
            parse_reviewers("@alice, bob  carol,"),
            ["alice", "bob", "carol"]
        );
    }

    #[test]
    fn an_agent_reply_fills_the_title_and_description() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-pr-ai", "reply");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.new_session();
        let index = state.active_index();
        let reply = lumen_core::session::Msg::assistant("feat: add search\n\nSearches the index.");
        state.chats.sessions[index].messages.push(reply);
        state.scm.depth.pr = Some(PrDialog {
            title: "Topic".to_owned(),
            reviewers: String::new(),
            draft: false,
            active: PrField::Body,
            base: "main".to_owned(),
            base_open: false,
            commits: Vec::new(),
            files: Vec::new(),
            loaded: false,
            busy: false,
            error: None,
            created: None,
            generated: true,
            drafting: Some(Some((state.chats.sessions[index].id.clone(), 0))),
        });
        assert!(state.scm_poll_ai_pr());
        let dialog = state.scm.depth.pr.as_ref();
        assert!(dialog.is_some_and(|d| d.title == "feat: add search" && d.drafting.is_none()));
        assert_eq!(state.scm.note.text(), "Searches the index.");
    }
}
