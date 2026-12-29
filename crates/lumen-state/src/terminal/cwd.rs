//! The terminal's working directory, shown in the hint row.
//!
//! A shell that reports it (`OSC 7`) is believed. For every other shell the directory of the
//! shell process is looked up on a worker after output arrived, at most once a second, so a
//! `cd` shows up without the UI thread ever waiting on the operating system.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};

use crate::State;
use lumen_common::host::home_dir;
use lumen_common::paths::tilde_display;

/// Lookups are at least this far apart.
const LOOKUP_EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct TerminalCwd {
    /// Process the values below belong to (a restart starts over).
    pid: Option<u32>,
    /// The last directory the lookup found.
    polled: Option<PathBuf>,
    job: Option<Job<Option<PathBuf>>>,
    checked: Option<Instant>,
    /// Output arrived since the last lookup started.
    stale: bool,
}

impl State {
    /// Pull a finished lookup and start the next one when output asks for it. True when the
    /// directory changed.
    pub(super) fn poll_terminal_cwd(&mut self, output: bool) -> bool {
        let Some(pid) = self
            .terms
            .term
            .session
            .as_ref()
            .filter(|session| !session.exited)
            .and_then(|session| session.process_id())
        else {
            return false;
        };
        let cwd = &mut self.terms.term.cwd;
        if cwd.pid != Some(pid) {
            *cwd = TerminalCwd {
                pid: Some(pid),
                stale: true,
                ..TerminalCwd::default()
            };
        }
        cwd.stale |= output;
        let mut changed = false;
        match cwd.job.as_ref().map(Job::poll) {
            Some(JobPoll::Done(found)) => {
                cwd.job = None;
                if found.is_some() && found != cwd.polled {
                    cwd.polled = found;
                    changed = true;
                }
            }
            Some(JobPoll::Lost) => cwd.job = None,
            Some(JobPoll::Pending) | None => {}
        }
        let reports_itself = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|session| session.reported_cwd().is_some());
        let cwd = &mut self.terms.term.cwd;
        if cwd.job.is_none()
            && cwd.stale
            && !reports_itself
            && cwd.checked.is_none_or(|at| at.elapsed() >= LOOKUP_EVERY)
        {
            cwd.stale = false;
            cwd.checked = Some(Instant::now());
            cwd.job = Some(Job::spawn(move || {
                lumen_terminal::terminal::process_cwd(pid)
            }));
        }
        changed
    }

    /// The directory the terminal's shell is in: what it reported, else what the lookup found.
    pub fn terminal_cwd(&self) -> Option<PathBuf> {
        // A remote tab's directory is on the other machine (the lookup would find `ssh`'s).
        if self.terminal_remote().is_some() {
            return None;
        }
        let reported = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(|session| session.reported_cwd());
        reported
            .map(PathBuf::from)
            .or_else(|| self.terms.term.cwd.polled.clone())
    }

    /// [`Self::terminal_cwd`] as the hint row shows it (`~/work/app`).
    pub fn terminal_cwd_label(&self) -> Option<String> {
        let path = self.terminal_cwd()?;
        Some(tilde_display(&path, home_dir().as_deref()))
    }
}
