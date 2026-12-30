//! Tests found in source, and the command that runs them for cargo, go and pytest.
//!
//! Discovery only reads files. Running a test runs repository code, so callers ask
//! [`crate::folder_review::needs_review`] first.

mod discover;
mod parse;
#[cfg(test)]
mod tests;

pub use discover::{detected, discover};
pub use parse::{Index, Location, Report, Status};

/// The tool that runs a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Runner {
    Cargo,
    Go,
    Pytest,
}

impl Runner {
    /// The tool's own name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cargo => "cargo",
            Self::Go => "go",
            Self::Pytest => "pytest",
        }
    }
}

/// One test found in source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestCase {
    pub runner: Runner,
    /// Folder the runner starts in, relative to the workspace; empty for the workspace itself.
    pub project: String,
    /// Path relative to the workspace, with `/` separators.
    pub file: String,
    /// 1-based line of the test function.
    pub line: usize,
    /// What the runner calls it: `mod::name` (cargo), `TestName` (go), `file::Class::name` (pytest).
    pub id: String,
}

impl TestCase {
    /// `file` as the runner names it: relative to the project folder.
    #[must_use]
    pub fn local_file(&self) -> &str {
        self.file
            .strip_prefix(&self.project)
            .map_or(self.file.as_str(), |rest| rest.trim_start_matches('/'))
    }
}

/// What to run of one runner.
#[derive(Clone, Copy, Debug)]
pub enum Scope<'a> {
    All,
    /// Every test of one source file.
    File(&'a str),
    One(&'a TestCase),
}

/// The shell command that runs `scope` with `runner`, over the discovered `cases`.
///
/// `None` when a name cannot be passed to a shell safely, or a file holds no test.
#[must_use]
pub fn command(runner: Runner, scope: Scope<'_>, cases: &[TestCase]) -> Option<String> {
    let dir = |file: &str| match file.rsplit_once('/') {
        Some((dir, _)) => format!("./{dir}"),
        None => ".".to_owned(),
    };
    Some(match (runner, scope) {
        (Runner::Cargo, Scope::All) => "cargo test --workspace --no-fail-fast".to_owned(),
        (Runner::Cargo, Scope::One(case)) => format!(
            "cargo test --workspace --no-fail-fast -- --exact {}",
            quote(&case.id)?
        ),
        (Runner::Cargo, Scope::File(name)) => {
            let ids: Vec<String> = cases
                .iter()
                .filter(|case| case.runner == runner && case.file == name)
                .map(|case| quote(&case.id))
                .collect::<Option<_>>()?;
            if ids.is_empty() {
                return None;
            }
            format!(
                "cargo test --workspace --no-fail-fast -- --exact {}",
                ids.join(" ")
            )
        }
        (Runner::Go, Scope::All) => "go test -json ./...".to_owned(),
        (Runner::Go, Scope::File(name)) => {
            let in_file: Vec<&TestCase> = cases
                .iter()
                .filter(|case| case.runner == runner && case.file == name)
                .collect();
            let local = in_file.first()?.local_file();
            let names: Vec<&str> = in_file.iter().map(|case| case.id.as_str()).collect();
            format!(
                "go test -json -run {} {}",
                quote(&format!("^({})$", names.join("|")))?,
                quote(&dir(local))?
            )
        }
        (Runner::Go, Scope::One(case)) => format!(
            "go test -json -run {} {}",
            quote(&format!("^{}$", case.id))?,
            quote(&dir(case.local_file()))?
        ),
        (Runner::Pytest, scope) => {
            let target = match scope {
                Scope::All => String::new(),
                Scope::File(file) => {
                    let case = cases.iter().find(|case| case.file == file)?;
                    format!(" {}", quote(case.local_file())?)
                }
                Scope::One(case) => format!(" {}", quote(&case.id)?),
            };
            let python = if cfg!(windows) { "python" } else { "python3" };
            format!("{python} -m pytest -v --tb=short{target}")
        }
    })
}

/// `text` as one double-quoted shell word. Refuses what `sh` or `cmd` would still expand
/// inside the quotes (a `$` only when it could start a variable).
fn quote(text: &str) -> Option<String> {
    let expands = text.contains(['"', '`', '%', '!', '\\', '\n', '\r'])
        || text.split('$').skip(1).any(|after| {
            after.starts_with(|c: char| c.is_alphanumeric() || "_({?#@*$-".contains(c))
        });
    (!expands && !text.starts_with('-')).then(|| format!("\"{text}\""))
}
