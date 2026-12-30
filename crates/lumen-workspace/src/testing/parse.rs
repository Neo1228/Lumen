//! Read a runner's output line by line.

use std::collections::{BTreeMap, HashMap};

use super::{Runner, TestCase};

/// How one test ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Skipped,
    Passed,
    /// Worst, so merging parameterised cases keeps a failure.
    Failed,
}

/// Where a failure was reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// As the runner printed it: relative to the workspace, the crate or the package.
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Default)]
struct Outcome {
    status: Option<Status>,
    location: Option<Location>,
}

/// The outcomes read from one run. Bounded by the number of tests the runner names.
#[derive(Debug)]
pub struct Report {
    runner: Runner,
    /// Keyed by (go package, runner's test name); the package is empty for the others.
    outcomes: BTreeMap<(String, String), Outcome>,
    /// The test whose failure text is being read.
    current: Option<(String, String)>,
}

const MAX_OUTCOMES: usize = 20_000;

impl Report {
    #[must_use]
    pub fn new(runner: Runner) -> Self {
        Self {
            runner,
            outcomes: BTreeMap::new(),
            current: None,
        }
    }

    /// Whether the run named any test.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self
            .outcomes
            .values()
            .any(|outcome| outcome.status.is_some())
    }

    pub fn feed(&mut self, line: &str) {
        match self.runner {
            Runner::Cargo => self.cargo(line),
            Runner::Go => self.go(line),
            Runner::Pytest => self.pytest(line),
        }
    }

    /// The outcomes arranged by test name, so that matching thousands of tests stays linear.
    #[must_use]
    pub fn index(&self) -> Index<'_> {
        let mut by_name: HashMap<&str, Vec<(&str, &Outcome)>> = HashMap::new();
        for ((package, name), outcome) in &self.outcomes {
            // Parameterised pytest cases are `id[...]`.
            let name = match self.runner {
                Runner::Pytest if name.ends_with(']') => {
                    name.split_once('[').map_or(name.as_str(), |(id, _)| id)
                }
                _ => name,
            };
            by_name.entry(name).or_default().push((package, outcome));
        }
        Index {
            runner: self.runner,
            by_name,
            #[cfg(test)]
            examined: Default::default(),
        }
    }

    fn entry(&mut self, key: (String, String)) -> Option<&mut Outcome> {
        if self.outcomes.len() >= MAX_OUTCOMES && !self.outcomes.contains_key(&key) {
            return None;
        }
        Some(self.outcomes.entry(key).or_default())
    }

    fn record(&mut self, package: &str, name: &str, status: Status) {
        if let Some(outcome) = self.entry((package.to_owned(), name.to_owned())) {
            outcome.status = outcome.status.max(Some(status));
        }
    }

    fn locate(&mut self, key: (String, String), location: Location) {
        if let Some(outcome) = self.entry(key) {
            outcome.location.get_or_insert(location);
        }
    }

    /// `test a::b ... ok` and `thread 'a::b' panicked at src/x.rs:3:5:`.
    fn cargo(&mut self, line: &str) {
        if let Some((name, result)) = line
            .strip_prefix("test ")
            .and_then(|rest| rest.split_once(" ... "))
        {
            let status = match result.split([' ', ',']).next() {
                Some("ok") => Status::Passed,
                Some("FAILED") => Status::Failed,
                Some("ignored") => Status::Skipped,
                _ => return,
            };
            let name = name.strip_suffix(" - should panic").unwrap_or(name);
            self.record("", name, status);
        } else if let Some(rest) = line.strip_prefix("thread '")
            && let Some((name, after)) = rest.split_once('\'')
            && let Some((_, at)) = after.split_once(" panicked at ")
            && let Some(location) = location(at)
        {
            self.locate((String::new(), name.to_owned()), location);
        }
    }

    /// `go test -json` events. Subtests (`TestX/case`) count through their parent's event.
    fn go(&mut self, line: &str) {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            return;
        };
        let field = |name: &str| event.get(name).and_then(serde_json::Value::as_str);
        let (Some(package), Some(test), Some(action)) =
            (field("Package"), field("Test"), field("Action"))
        else {
            return;
        };
        let parent = test.split('/').next().unwrap_or(test);
        let status = match action {
            "pass" => Status::Passed,
            "fail" => Status::Failed,
            "skip" => Status::Skipped,
            "output" => {
                if let Some(output) = field("Output")
                    && let Some(at) = location(output.trim_start())
                    && at.file.ends_with("_test.go")
                {
                    self.locate((package.to_owned(), parent.to_owned()), at);
                }
                return;
            }
            _ => return,
        };
        if parent == test {
            self.record(package, parent, status);
        }
    }

    /// `-v` progress lines, then `--tb=short` blocks headed `___ Class.name ___`.
    fn pytest(&mut self, line: &str) {
        if line.starts_with("___") {
            let title = line.trim_matches(['_', ' ']).replace('.', "::");
            self.current = self
                .outcomes
                .keys()
                .find(|(_, id)| id.split_once("::").is_some_and(|(_, name)| name == title))
                .cloned();
            return;
        }
        if let Some(key) = &self.current
            && let Some(at) = location(line)
            && at.file.ends_with(".py")
        {
            let key = key.clone();
            self.locate(key, at);
            return;
        }
        for (word, status) in [
            (" PASSED", Status::Passed),
            (" FAILED", Status::Failed),
            (" ERROR", Status::Failed),
            (" SKIPPED", Status::Skipped),
            (" XFAIL", Status::Skipped),
            (" XPASS", Status::Passed),
        ] {
            if let Some((id, _)) = line.split_once(word)
                && id.contains("::")
                && !id.starts_with(' ')
            {
                self.record("", id, status);
                return;
            }
        }
    }
}

/// A [`Report`] looked up by test.
#[derive(Debug)]
pub struct Index<'a> {
    runner: Runner,
    by_name: HashMap<&'a str, Vec<(&'a str, &'a Outcome)>>,
    /// Outcomes looked at, to keep matching linear.
    #[cfg(test)]
    pub(super) examined: std::cell::Cell<usize>,
}

impl<'a> Index<'a> {
    /// The outcome of `case`, with where it failed.
    #[must_use]
    pub fn of(&self, case: &TestCase) -> Option<(Status, Option<&'a Location>)> {
        if case.runner != self.runner {
            return None;
        }
        let dir = case
            .local_file()
            .rsplit_once('/')
            .map_or("", |(dir, _)| dir);
        let found = self.by_name.get(case.id.as_str())?;
        #[cfg(test)]
        self.examined.set(self.examined.get() + found.len());
        found
            .iter()
            .filter(|(package, _)| {
                self.runner != Runner::Go
                    || dir.is_empty()
                    || *package == dir
                    || package
                        .strip_suffix(dir)
                        .is_some_and(|head| head.ends_with('/'))
            })
            .filter_map(|(_, outcome)| Some((outcome.status?, outcome.location.as_ref())))
            .max_by_key(|(status, _)| *status)
    }
}

/// `path:line` at the start of `text`, whatever follows the number.
fn location(text: &str) -> Option<Location> {
    let (file, rest) = text.split_once(':')?;
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let line = rest[..digits].parse().ok()?;
    (!file.is_empty() && !file.contains(' ')).then(|| Location {
        file: file.to_owned(),
        line,
    })
}
