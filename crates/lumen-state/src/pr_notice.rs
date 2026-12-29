//! Where a "checks finished" notice leads: the pull request's Checks tab, and from a failed one,
//! straight to the agent that can fix it.

use std::path::{Path, PathBuf};

use crate::State;
use crate::forge_pages::PrTab;
use crate::status::StatusMessage;

/// Marks a notice target as a pull request rather than a chat (session ids hold no control bytes).
const PREFIX: &str = "\u{2}pr\u{1f}";

/// A notice target naming request `number` of the checkout at `folder`.
pub(crate) fn pr_target(folder: &str, number: u64, failed: bool) -> String {
    format!("{PREFIX}{folder}\u{1f}{number}\u{1f}{}", u8::from(failed))
}

pub(crate) fn is_pr_target(target: &str) -> bool {
    target.starts_with(PREFIX)
}

fn parse(target: &str) -> Option<(PathBuf, u64, bool)> {
    let mut parts = target.strip_prefix(PREFIX)?.split('\u{1f}');
    let folder = PathBuf::from(parts.next()?);
    let number = parts.next()?.parse().ok()?;
    Some((folder, number, parts.next()? == "1"))
}

impl State {
    /// Open the pull request a notice names, on its Checks tab, in its own workspace. False when
    /// the checkout is gone.
    pub(crate) fn open_pr_notice(&mut self, target: &str) -> bool {
        let Some((folder, number, _)) = parse(target) else {
            return false;
        };
        if !folder.is_dir() {
            return false;
        }
        if !same_folder(&folder, &self.ws.cwd) {
            self.set_workspace(&folder);
            if !same_folder(&folder, &self.ws.cwd) {
                return false;
            }
        }
        self.open_forge_pr(&number.to_string());
        self.set_forge_pr_tab(PrTab::Checks);
        true
    }

    /// Whether toast `id` reports failed checks, so it can offer a fix.
    #[must_use]
    pub fn toast_offers_fix(&self, id: u64) -> bool {
        self.toasts()
            .iter()
            .find(|toast| toast.id == id)
            .and_then(|toast| parse(&toast.session_id))
            .is_some_and(|(_, _, failed)| failed)
    }

    /// "Fix with agent" on a failed-checks toast: open the request and hand its failed check to
    /// the agent once the checks are read.
    pub fn fix_toast_checks(&mut self, id: u64) -> bool {
        let Some(target) = self
            .toasts()
            .iter()
            .find(|toast| toast.id == id)
            .map(|toast| toast.session_id.clone())
        else {
            return false;
        };
        self.dismiss_toast(id);
        if !self.open_pr_notice(&target) {
            self.report_missing_target();
            return false;
        }
        self.terms.handoff.fix_failed_checks = Some(self.forge.pr.selector.clone());
        true
    }

    /// The checks of the open request were read: send the first failed one if a toast asked.
    pub(crate) fn fix_failed_checks_if_asked(&mut self) {
        let Some(selector) = self.terms.handoff.fix_failed_checks.take() else {
            return;
        };
        if selector != self.forge.pr.selector {
            return;
        }
        let failed = self.forge.pr.checks.iter().position(|check| {
            [&check.conclusion, &check.status].iter().any(|word| {
                matches!(
                    word.to_ascii_lowercase().as_str(),
                    "failure" | "failed" | "error" | "timed_out"
                )
            })
        });
        match failed {
            Some(index) => self.ask_agent_about_pr_check(index),
            None => {
                self.status = StatusMessage::info(crate::i18n::tr("review_loop.check.none_failed"));
            }
        }
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let canonical = |path: &Path| {
        lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    };
    canonical(a) == canonical(b)
}
