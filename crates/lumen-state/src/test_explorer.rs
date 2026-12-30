//! The inspector's Tests tab: tests found in source, run off the window thread.
//!
//! Listing only reads files. Running executes the folder's own code, so a folder with anything
//! unreviewed runs nothing until the user has been through the trust screen.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lumen_workspace::folder_review;
use lumen_workspace::hooks::{Script, run_sandboxed_streaming};
use lumen_workspace::testing::{self, Location, Report, Runner, Scope, TestCase};

pub use lumen_workspace::testing::Status as TestStatus;

use crate::State;
use crate::status::StatusMessage;

const RUN_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Output lines kept to say why a run named no test.
const TAIL_LINES: usize = 20;

/// One row of the list.
#[derive(Clone, Debug)]
pub struct TestRow {
    pub case: TestCase,
    pub status: Option<TestStatus>,
    /// Where the last run reported the failure.
    pub failure: Option<Location>,
}

#[derive(Default)]
pub(crate) struct TestPanel {
    /// Whether the workspace names a test project, as of its last file listing.
    available: bool,
    /// The folder `rows` came from.
    root: PathBuf,
    rows: Vec<TestRow>,
    listing: bool,
    /// Set while a run is on; storing `true` stops it.
    running: Option<Arc<AtomicBool>>,
    needs_review: bool,
    note: Option<String>,
}

/// What one command runs: a runner in a project folder.
type Group = (Runner, String);

/// Results by file, then test id, matched on the worker so the window thread only copies them.
type Matched = HashMap<String, HashMap<String, (TestStatus, Option<Location>)>>;

enum RunEnd {
    NeedsReview,
    Done {
        results: Matched,
        /// Why a runner named no test although it failed.
        failure: Option<String>,
        cancelled: bool,
    },
}

impl State {
    /// Whether the Tests tab has something to offer in this workspace.
    #[must_use]
    pub fn tests_available(&self) -> bool {
        self.code.testing.available
    }

    /// Look for a test project again: the workspace or its files changed.
    pub(crate) fn probe_tests(&mut self) {
        self.code.testing.available = testing::detected(&self.ws.cwd);
    }

    /// The listed tests of this workspace.
    #[must_use]
    pub fn test_rows(&self) -> &[TestRow] {
        if self.code.testing.root == self.ws.cwd {
            &self.code.testing.rows
        } else {
            &[]
        }
    }

    #[must_use]
    pub fn tests_listing(&self) -> bool {
        self.code.testing.listing
    }

    #[must_use]
    pub fn tests_running(&self) -> bool {
        self.code.testing.running.is_some()
    }

    /// The last run was refused: the folder waits for review.
    #[must_use]
    pub fn tests_need_review(&self) -> bool {
        self.code.testing.needs_review && self.code.testing.root == self.ws.cwd
    }

    /// Why the last run named no test.
    #[must_use]
    pub fn tests_note(&self) -> Option<&str> {
        self.code
            .testing
            .note
            .as_deref()
            .filter(|_| self.code.testing.root == self.ws.cwd)
    }

    /// List the tests again from source.
    pub fn tests_refresh(&mut self) {
        if self.code.testing.listing || self.tests_running() {
            return;
        }
        self.code.testing.listing = true;
        let root = self.ws.cwd.clone();
        let worker_root = root.clone();
        let old = self.test_rows().to_vec();
        self.spawn_task(
            lumen_i18n::tr("tests.listing"),
            move || list_tests(&worker_root, old),
            move |s, rows| s.install_tests(root, rows),
        );
    }

    fn install_tests(&mut self, root: PathBuf, rows: Vec<TestRow>) {
        let panel = &mut self.code.testing;
        panel.listing = false;
        if panel.root != root {
            panel.note = None;
            panel.needs_review = false;
        }
        panel.root = root;
        panel.rows = rows;
        self.status = StatusMessage::ready();
        self.mark_dirty();
    }

    /// Run every listed test.
    pub fn tests_run_all(&mut self) {
        let mut groups: Vec<Group> = self
            .test_rows()
            .iter()
            .map(|row| (row.case.runner, row.case.project.clone()))
            .collect();
        groups.sort_unstable();
        groups.dedup();
        self.start_tests(&groups, None, None);
    }

    /// Run the tests of the file of row `index`.
    pub fn tests_run_file(&mut self, index: usize) {
        if let Some(case) = self.test_rows().get(index).map(|row| row.case.clone()) {
            self.start_tests(&[(case.runner, case.project)], Some(case.file), None);
        }
    }

    /// Run the test of row `index`.
    pub fn tests_run_one(&mut self, index: usize) {
        if let Some(case) = self.test_rows().get(index).map(|row| row.case.clone()) {
            self.start_tests(&[(case.runner, case.project.clone())], None, Some(case));
        }
    }

    /// Stop the run that is on.
    pub fn tests_cancel(&mut self) {
        if let Some(cancel) = &self.code.testing.running {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Open the failure of row `index` when it names a file here, else the test itself.
    pub fn tests_open(&mut self, index: usize) {
        let Some(row) = self.test_rows().get(index) else {
            return;
        };
        let at = row
            .failure
            .as_ref()
            .map(|at| Location {
                // go names a file by itself, relative to its package.
                file: if Path::new(&row.case.file).ends_with(&at.file) {
                    row.case.file.clone()
                } else {
                    Path::new(&row.case.project)
                        .join(&at.file)
                        .to_string_lossy()
                        .into_owned()
                },
                line: at.line,
            })
            .filter(|at| self.ws.cwd.join(&at.file).is_file())
            .map_or_else(
                || format!("{}:{}", row.case.file, row.case.line),
                |at| format!("{}:{}", at.file, at.line),
            );
        self.open_file(&at);
    }

    fn start_tests(&mut self, groups: &[Group], file: Option<String>, one: Option<TestCase>) {
        if self.code.testing.running.is_some() || self.code.testing.listing || groups.is_empty() {
            return;
        }
        let cases: Vec<TestCase> = self.test_rows().iter().map(|r| r.case.clone()).collect();
        let scope = match (&one, &file) {
            (Some(case), _) => Scope::One(case),
            (None, Some(file)) => Scope::File(file),
            (None, None) => Scope::All,
        };
        let commands: Vec<(Group, Option<String>)> = groups
            .iter()
            .map(|group| {
                let of_group: Vec<TestCase> = cases
                    .iter()
                    .filter(|case| case.runner == group.0 && case.project == group.1)
                    .cloned()
                    .collect();
                (group.clone(), testing::command(group.0, scope, &of_group))
            })
            .collect();
        let selected = |case: &TestCase| match (&one, &file) {
            (Some(one), _) => case == one,
            (None, Some(file)) => case.file == *file,
            (None, None) => true,
        };
        for row in &mut self.code.testing.rows {
            if selected(&row.case) {
                row.status = None;
                row.failure = None;
            }
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.code.testing.running = Some(Arc::clone(&cancel));
        self.code.testing.note = None;
        self.code.testing.needs_review = false;
        let root = self.ws.cwd.clone();
        let data_dir = self.host.data_dir.clone();
        let worker_root = root.clone();
        self.spawn_task(
            lumen_i18n::tr("tests.running"),
            move || run_tests(&data_dir, &worker_root, &commands, &cases, &cancel),
            move |s, end| s.finish_tests(&root, end),
        );
        self.mark_dirty();
    }

    fn finish_tests(&mut self, root: &Path, end: RunEnd) {
        self.code.testing.running = None;
        self.status = StatusMessage::ready();
        self.mark_dirty();
        if self.code.testing.root != root {
            return;
        }
        match end {
            RunEnd::NeedsReview => {
                self.code.testing.needs_review = true;
                self.status = StatusMessage::info(lumen_i18n::tr("tests.needs_review"));
            }
            RunEnd::Done {
                results,
                failure,
                cancelled,
            } => {
                for row in &mut self.code.testing.rows {
                    let found = results
                        .get(&row.case.file)
                        .and_then(|file| file.get(&row.case.id));
                    if let Some((status, at)) = found {
                        row.status = Some(*status);
                        row.failure.clone_from(at);
                    }
                }
                self.code.testing.note = if cancelled {
                    Some(lumen_i18n::tr("tests.stopped"))
                } else {
                    failure
                };
            }
        }
    }
}

/// Worker half of a listing: the tests in source, keeping what the last run said of them.
fn list_tests(root: &Path, old: Vec<TestRow>) -> Vec<TestRow> {
    let mut last: HashMap<(String, String), (Option<TestStatus>, Option<Location>)> = old
        .into_iter()
        .map(|row| ((row.case.file, row.case.id), (row.status, row.failure)))
        .collect();
    testing::discover(root)
        .into_iter()
        .map(|case| {
            let (status, failure) = last
                .remove(&(case.file.clone(), case.id.clone()))
                .unwrap_or_default();
            TestRow {
                case,
                status,
                failure,
            }
        })
        .collect()
}

fn match_results(reports: &[(Group, Report)], cases: &[TestCase]) -> Matched {
    let indexes: HashMap<&Group, _> = reports
        .iter()
        .map(|(group, report)| (group, report.index()))
        .collect();
    let mut results = Matched::new();
    for case in cases {
        let group = (case.runner, case.project.clone());
        if let Some((status, at)) = indexes.get(&group).and_then(|index| index.of(case)) {
            results
                .entry(case.file.clone())
                .or_default()
                .insert(case.id.clone(), (status, at.cloned()));
        }
    }
    results
}

/// Worker half of a run: nothing is spawned for a folder that waits for review.
fn run_tests(
    data_dir: &Path,
    root: &Path,
    commands: &[(Group, Option<String>)],
    cases: &[TestCase],
    cancel: &AtomicBool,
) -> RunEnd {
    if folder_review::needs_review(data_dir, root) {
        return RunEnd::NeedsReview;
    }
    // A window opened from the desktop has a short `PATH`; tools live on the login one.
    let env: Vec<(String, String)> = lumen_common::proc::login_env::var_os("PATH")
        .and_then(|path| path.into_string().ok())
        .map(|path| ("PATH".to_owned(), path))
        .into_iter()
        .collect();
    let mut reports = Vec::new();
    let mut failure = None;
    for (group, command) in commands {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let Some(command) = command else {
            failure = Some(lumen_i18n::tr("tests.cannot_name"));
            continue;
        };
        let mut report = Report::new(group.0);
        let folder = root.join(&group.1);
        let mut tail: VecDeque<String> = VecDeque::with_capacity(TAIL_LINES);
        let outcome = run_sandboxed_streaming(
            &Script {
                cwd: &folder,
                command,
                env: &env,
            },
            data_dir,
            "test",
            RUN_TIMEOUT,
            cancel,
            &mut |_, line| {
                report.feed(line);
                if tail.len() == TAIL_LINES {
                    tail.pop_front();
                }
                tail.push_back(line.to_owned());
            },
        );
        if !outcome.ok && !outcome.cancelled && report.is_empty() {
            let mut text = format!("$ {command}\n");
            if tail.is_empty() {
                text.push_str(&outcome.stderr);
            } else {
                text.push_str(&Vec::from(tail).join("\n"));
            }
            if lumen_common::sandbox::load_level(data_dir) != lumen_common::sandbox::Level::Off {
                text.push('\n');
                text.push_str(&lumen_i18n::tr_with(
                    "tests.sandbox_note",
                    &[("command", command)],
                ));
            }
            failure = Some(text);
        }
        reports.push((group.clone(), report));
    }
    RunEnd::Done {
        results: match_results(&reports, cases),
        failure,
        cancelled: cancel.load(Ordering::SeqCst),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreviewed_folder_runs_nothing() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-tests-tab", "untrusted");
        let work = dir.join("work");
        std::fs::create_dir_all(work.join(".lumen")).expect("scratch folder is writable");
        std::fs::write(work.join(".lumen/hooks.json"), "{\"on_stop\":[\"true\"]}")
            .expect("scratch folder is writable");
        let marker = work.join("ran");
        let commands = [(
            (Runner::Cargo, String::new()),
            Some("echo x > ran".to_owned()),
        )];
        let cancel = AtomicBool::new(false);
        let end = run_tests(&dir.join("data"), &work, &commands, &[], &cancel);
        assert!(matches!(end, RunEnd::NeedsReview));
        assert!(!marker.exists());
        let entries = folder_review::review(&dir.join("data"), &work);
        folder_review::record(&dir.join("data"), &work, &entries).expect("record is writable");
        let end = run_tests(&dir.join("data"), &work, &commands, &[], &cancel);
        assert!(matches!(end, RunEnd::Done { .. }));
        assert!(marker.exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_run_stays_under_the_command_sandbox() {
        use lumen_common::sandbox::{Level, scoped_level};
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-tests-tab", "sandbox");
        let outside = Path::new("/var/tmp").join(format!("lumen-tests-{}", std::process::id()));
        let command = format!("echo x > {}", outside.display());
        let _level = scoped_level(Level::Offline);
        let commands = [((Runner::Cargo, String::new()), Some(command.clone()))];
        let end = run_tests(
            &dir.join("data"),
            &dir,
            &commands,
            &[],
            &AtomicBool::new(false),
        );
        let escaped = outside.exists();
        let _ = std::fs::remove_file(&outside);
        assert!(!escaped);
        assert!(
            matches!(&end, RunEnd::Done { failure: Some(text), .. } if text.contains(&command))
        );
    }
}
