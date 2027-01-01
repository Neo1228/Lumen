//! The gates in front of everything that commits, pushes or publishes text: a certain finding of
//! the secret scanner stops the action until the user takes the one way on, a possible one only
//! warns. Scans run on the worker thread of the action.

use std::path::{Path, PathBuf};

use lumen_common::secrets::outgoing::{COMMIT_MESSAGE, Outgoing, Scan, named_remote, scan};
use lumen_common::secrets::scan::{Leak, Tier, scan_text};
use lumen_git::{Blocked, GitError};
use lumen_i18n::{Arg, tr, tr_args};

use crate::State;

#[cfg(test)]
mod tests;

/// Findings named in one warning or status line.
const NAMED: usize = 3;

/// What the user let through: only for the gate (commit or push) that stopped on it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Accepted {
    pub(crate) push: bool,
    pub(crate) leaks: Vec<Leak>,
}

/// What did not stop the action and is still worth saying.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Warnings {
    possible: Vec<Leak>,
    truncated: bool,
}

impl Warnings {
    pub(crate) fn text(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.possible.is_empty() {
            parts.push(tr_args(
                "git.secrets.possible",
                &[("list", Arg::Str(&named(&self.possible)))],
            ));
        }
        if self.truncated {
            parts.push(tr("git.secrets.truncated"));
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

fn named(leaks: &[Leak]) -> String {
    let mut list: Vec<String> = leaks.iter().take(NAMED).map(Leak::label).collect();
    if leaks.len() > NAMED {
        list.push("…".to_owned());
    }
    list.join(", ")
}

/// Stop on the certain findings of `found` that are not in `accepted`.
pub(crate) fn judge(
    found: Scan,
    accepted: &[Leak],
    push: bool,
    warnings: &mut Warnings,
) -> Result<(), GitError> {
    warnings.truncated |= found.truncated;
    let mut certain = Vec::new();
    for leak in found.leaks {
        if leak.tier == Tier::Possible {
            warnings.possible.push(leak);
        } else if !accepted.iter().any(|ok| ok.same_as(&leak)) {
            certain.push(leak);
        }
    }
    if certain.is_empty() {
        return Ok(());
    }
    Err(GitError::Secrets(Box::new(Blocked {
        push,
        leaks: certain,
        step: 0,
    })))
}

/// The scan of `what` in `root`; an unreadable repository stops the action with git's reason.
pub(crate) fn read(root: &Path, what: Outgoing<'_>) -> Result<Scan, GitError> {
    scan(root, what).map_err(GitError::Command)
}

/// Add the findings of the title and body of a pull request.
pub(crate) fn add_request_text(found: &mut Scan, title: &str, body: &str) {
    scan_text(&tr("git.secrets.pr_title"), 1, title, &mut found.leaks);
    scan_text(&tr("git.secrets.pr_body"), 1, body, &mut found.leaks);
}

/// How long finding the list of a stopped rebase may take.
const REBASE_LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The gate of one `git <args>`: nothing for commands that neither commit nor push. Going on
/// with a rebase is refused while it would run commands that Lumen did not write.
pub(crate) fn git_gate(
    root: &Path,
    args: &[String],
    accepted: &Accepted,
    warnings: &mut Warnings,
) -> Result<(), GitError> {
    let mut words = args.iter();
    // Skip `-c name=value` and other leading options.
    let verb = loop {
        match words.next().map(String::as_str) {
            Some("-c") => _ = words.next(),
            Some(word) if word.starts_with('-') => {}
            word => break word,
        }
    };
    let goes_on = |arg: &String| arg == "--continue" || arg == "--skip";
    if verb == Some("rebase") && args.iter().any(goes_on) {
        lumen_git::scm::refuse_foreign_commands(root, REBASE_LIST_TIMEOUT)?;
    }
    let push = match verb {
        Some("commit") => false,
        // Continuing records the resolved files.
        Some("rebase" | "cherry-pick" | "revert") if args.iter().any(|a| a == "--continue") => {
            false
        }
        Some("push") if !args.iter().any(|a| a == "--delete") => true,
        _ => return Ok(()),
    };
    let what = if push {
        let after = args.iter().skip_while(|a| *a != "push").skip(1);
        Outgoing::Push(named_remote(after.map(String::as_str)))
    } else {
        Outgoing::Staged
    };
    let mut found = read(root, what)?;
    if !push {
        for pair in args.windows(2).filter(|pair| pair[0] == "-m") {
            scan_text(COMMIT_MESSAGE, 1, &pair[1], &mut found.leaks);
        }
    }
    let allowed: &[Leak] = if accepted.push == push {
        &accepted.leaks
    } else {
        &[]
    };
    judge(found, allowed, push, warnings)
}

/// Which action the scanner stopped; decides the words of the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopKind {
    Commit,
    Push,
    PullRequest,
    PullRequestEdit,
}

type Resume = Box<dyn FnOnce(&mut State, Vec<Leak>) + Send>;

/// A stopped action waiting for the user.
pub struct SecretStop {
    kind: StopKind,
    leaks: Vec<Leak>,
    cwd: PathBuf,
    resume: Resume,
}

impl std::fmt::Debug for SecretStop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretStop")
            .field("kind", &self.kind)
            .field("leaks", &self.leaks)
            .finish_non_exhaustive()
    }
}

impl SecretStop {
    #[must_use]
    pub fn kind(&self) -> StopKind {
        self.kind
    }

    /// One `path:line (rule)` per finding; never the secret.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.leaks.iter().map(Leak::label).collect()
    }
}

impl State {
    /// The question the view shows over the app.
    #[must_use]
    pub fn secret_stop(&self) -> Option<&SecretStop> {
        self.scm.stop.as_ref()
    }

    /// Ask about `leaks`; `resume` runs the action again with them accepted.
    pub(crate) fn open_secret_stop(
        &mut self,
        kind: StopKind,
        leaks: Vec<Leak>,
        resume: impl FnOnce(&mut State, Vec<Leak>) + Send + 'static,
    ) {
        self.scm.stop = Some(SecretStop {
            kind,
            leaks,
            cwd: self.ws.cwd.clone(),
            resume: Box::new(resume),
        });
    }

    /// Keep the action stopped.
    pub fn secret_stop_cancel(&mut self) {
        self.scm.stop = None;
    }

    /// The one way on: run the stopped action with these findings accepted.
    pub fn secret_stop_proceed(&mut self) {
        let Some(stop) = self.scm.stop.take() else {
            return;
        };
        // The question was about another workspace's files.
        if stop.cwd == self.ws.cwd {
            (stop.resume)(self, stop.leaks);
        }
    }
}
