//! The pull-request dialog: title, body, draft flag and reviewers, with a description generated
//! from the branch's commits and changed files. Creating pushes the branch when it is not
//! published and then runs the forge's CLI.

use std::path::Path;
use std::time::Duration;

use crate::State;
use crate::git::scm::depth::{DepthRead, PrDialog, PrField};
use crate::git::scm::read::git_text;
use crate::git::shell_quote;
use crate::i18n::tr;
use crate::status::StatusMessage;

/// Files named in a generated description before it says "and N more".
const BODY_FILES: usize = 20;
/// Commits named in a generated description.
const BODY_COMMITS: usize = 30;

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
            shell_quote(title),
            shell_quote(body),
            shell_quote(base)
        )
    } else {
        format!(
            "gh pr create --title {} --body {} --base {}",
            shell_quote(title),
            shell_quote(body),
            shell_quote(base)
        )
    };
    if draft {
        cmd.push_str(" --draft");
    }
    if !reviewers.is_empty() {
        cmd.push_str(&format!(
            " --reviewer {}",
            shell_quote(&reviewers.join(","))
        ));
    }
    cmd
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
            commits: Vec::new(),
            files: Vec::new(),
            busy: false,
            error: None,
            created: None,
            generated: false,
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
        let Some(dialog) = self.scm.depth.pr.as_mut() else {
            return;
        };
        match result {
            Ok((commits, files)) => {
                dialog.commits = commits;
                dialog.files = files;
            }
            Err(e) => dialog.error = Some(e),
        }
        if !dialog.generated {
            dialog.generated = true;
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

    /// Why the dialog cannot create the request yet.
    pub fn scm_pr_blocker(&self) -> Option<&'static str> {
        let dialog = self.scm.depth.pr.as_ref()?;
        if dialog.busy {
            return Some("git.pr.creating");
        }
        if dialog.created.is_some() {
            return Some("git.pr.created_already");
        }
        match self.pr_values() {
            Some((title, ..)) if title.is_empty() => Some("git.pr.title_empty"),
            _ => None,
        }
    }

    /// Create the request: push the branch when needed, then run the forge CLI.
    pub fn scm_pr_submit(&mut self) {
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
        let timeout = crate::git::scm::remote_timeout(self.shell_timeout);
        let work_root = root.clone();
        self.spawn_task(
            "pull request",
            move || {
                if let Some((remote, has_upstream)) = publish {
                    let args: Vec<&str> = if has_upstream {
                        vec!["push"]
                    } else {
                        vec!["push", "--set-upstream", &remote, "HEAD"]
                    };
                    git_text(&work_root, &args, timeout).map_err(|e| e.to_string())?;
                }
                let gitlab = lumen_integrations::forge::forge_for_cwd(&work_root)
                    .is_ok_and(|f| f.kind() == lumen_integrations::forge::ForgeKind::GitLab);
                let command = create_command(gitlab, &title, &body, &base, draft, &reviewers);
                crate::git::run_shell_in(&work_root, &command, timeout).map_err(|e| e.to_string())
            },
            |s, result| s.scm_pr_finished(result),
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
                dialog.created = Some(url);
                self.status = StatusMessage::success(tr("git.pr.created"));
                self.scm_refresh_now();
            }
            Err(e) => {
                dialog.error = Some(e.clone());
                self.status = StatusMessage::error(tr("git.pr.failed"));
            }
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
            crate::status::copy_failed().to_owned()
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
    fn reviewers_split_on_commas_and_spaces() {
        assert_eq!(
            parse_reviewers("@alice, bob  carol,"),
            ["alice", "bob", "carol"]
        );
    }
}
