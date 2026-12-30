//! Find tests by reading source lines. Nothing is built or imported.

use std::collections::BTreeSet;
use std::path::Path;

use ignore::WalkBuilder;

use super::{Runner, TestCase};

const MAX_FILES: usize = 20_000;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_TESTS: usize = 5_000;
const PYTHON_MARKERS: [&str; 5] = [
    "pytest.ini",
    "pyproject.toml",
    "conftest.py",
    "setup.py",
    "tox.ini",
];

/// Folders whose children are projects of their own.
const PROJECT_DIRS: [&str; 4] = ["apps", "crates", "packages", "services"];
const MAX_PROBED_DIRS: usize = 200;

fn marked(dir: &Path) -> bool {
    ["Cargo.toml", "go.mod"]
        .iter()
        .chain(&PYTHON_MARKERS)
        .any(|name| dir.join(name).is_file())
}

fn subdirs(dir: &Path) -> impl Iterator<Item = std::path::PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .take(MAX_PROBED_DIRS)
}

/// Whether `root`, a folder in it or one below [`PROJECT_DIRS`] names a project a runner knows.
/// Cheap: a bounded number of `stat`s.
#[must_use]
pub fn detected(root: &Path) -> bool {
    marked(root)
        || subdirs(root).any(|dir| marked(&dir))
        || PROJECT_DIRS
            .iter()
            .any(|name| subdirs(&root.join(name)).any(|dir| marked(&dir)))
}

/// Folders holding each runner's project files, relative to the workspace.
#[derive(Default)]
struct Projects {
    cargo: BTreeSet<String>,
    go: BTreeSet<String>,
    python: BTreeSet<String>,
}

/// The folders from the workspace down to the one holding `file`.
fn ancestors(file: &str) -> impl DoubleEndedIterator<Item = &str> {
    let below: Vec<&str> = file.match_indices('/').map(|(at, _)| &file[..at]).collect();
    std::iter::once("").chain(below)
}

/// The tests under `root`, ordered by file and line. Ignored and hidden files are skipped.
///
/// A cargo or pytest test runs in the outermost folder with project files (a workspace or
/// `rootdir`), a go test in its own module.
#[must_use]
pub fn discover(root: &Path) -> Vec<TestCase> {
    let mut projects = Projects::default();
    let mut files = Vec::new();
    let walk = WalkBuilder::new(root)
        .require_git(false)
        .sort_by_file_path(Ord::cmp)
        .build();
    for entry in walk.flatten().take(MAX_FILES) {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Some(file) = entry.path().strip_prefix(root).ok().and_then(Path::to_str) else {
            continue;
        };
        let file = file.replace('\\', "/");
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", &file));
        match name {
            "Cargo.toml" => projects.cargo.insert(dir.to_owned()),
            "go.mod" => projects.go.insert(dir.to_owned()),
            name if PYTHON_MARKERS.contains(&name) => projects.python.insert(dir.to_owned()),
            _ => false,
        };
        let test_file = name.ends_with(".rs")
            || name.ends_with("_test.go")
            || name.ends_with(".py") && (name.starts_with("test_") || name.ends_with("_test.py"));
        if test_file {
            files.push(file);
        }
    }
    let mut cases = Vec::new();
    for file in files {
        if cases.len() >= MAX_TESTS {
            break;
        }
        scan(root, &projects, &file, &mut cases);
    }
    cases.truncate(MAX_TESTS);
    cases
}

/// Add the tests of `file`, when a project holds it.
fn scan(root: &Path, projects: &Projects, file: &str, cases: &mut Vec<TestCase>) {
    let (project, read): (_, fn(&str, &str, &mut Vec<TestCase>)) = if file.ends_with(".rs") {
        (
            ancestors(file).find(|dir| projects.cargo.contains(*dir)),
            rust,
        )
    } else if file.ends_with(".go") {
        (
            ancestors(file).rfind(|dir| projects.go.contains(*dir)),
            golang,
        )
    } else {
        (
            ancestors(file).find(|dir| projects.python.contains(*dir)),
            pytest,
        )
    };
    let Some(project) = project else {
        return;
    };
    let path = root.join(file);
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_FILE_BYTES)
        && let Ok(text) = std::fs::read_to_string(&path)
    {
        let local = file
            .strip_prefix(project)
            .map_or(file, |rest| rest.trim_start_matches('/'));
        let first = cases.len();
        read(local, &text, cases);
        for case in &mut cases[first..] {
            project.clone_into(&mut case.project);
            file.clone_into(&mut case.file);
        }
    }
}

fn identifier(text: &str) -> &str {
    let end = text
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    &text[..end]
}

/// The module path a file gives its items, as libtest prints it.
fn rust_module(file: &str) -> Vec<&str> {
    let parts: Vec<&str> = file.split('/').collect();
    // Each file under `tests/`, `benches/` or `examples/` is its own crate root.
    let Some(src) = parts.iter().rposition(|part| *part == "src") else {
        return Vec::new();
    };
    let mut module: Vec<&str> = parts[src + 1..].to_vec();
    if module.first() == Some(&"bin") {
        module.drain(..module.len().min(2));
    }
    if let Some(last) = module.pop() {
        let stem = last.strip_suffix(".rs").unwrap_or(last);
        if !matches!(stem, "lib" | "main" | "mod") {
            module.push(stem);
        }
    }
    module
}

/// `#[test]`-like attributes (`test`, `tokio::test`, `test_case`), then the next `fn`.
/// Inline `mod` blocks are followed by indentation, which formatted code keeps.
fn rust(file: &str, text: &str, cases: &mut Vec<TestCase>) {
    let base = rust_module(file);
    let mut mods: Vec<(usize, &str)> = Vec::new();
    let mut pending = false;
    for (index, line) in text.lines().enumerate() {
        let indent = line.len() - line.trim_start().len();
        let mut rest = line.trim();
        if rest == "}" {
            if mods.last().is_some_and(|(at, _)| *at == indent) {
                mods.pop();
            }
            continue;
        }
        while let Some(attribute) = rest.strip_prefix("#[") {
            let path = attribute
                .split(['(', ']', ' ', '='])
                .next()
                .unwrap_or_default();
            pending |= matches!(path.rsplit("::").next(), Some("test" | "rstest"));
            rest = attribute
                .rsplit_once(']')
                .map_or("", |(_, after)| after.trim_start());
        }
        let mut words = rest.split_whitespace();
        let mut word = words.next();
        while word.is_some_and(|w| w.starts_with("pub") || matches!(w, "async" | "unsafe")) {
            word = words.next();
        }
        match (word, words.next()) {
            (Some("mod"), Some(name)) if rest.ends_with('{') => {
                mods.push((indent, identifier(name)));
            }
            (Some("fn"), Some(name)) if pending => {
                pending = false;
                let id = base
                    .iter()
                    .copied()
                    .chain(mods.iter().map(|(_, name)| *name))
                    .chain([identifier(name)])
                    .collect::<Vec<_>>()
                    .join("::");
                cases.push(TestCase {
                    runner: Runner::Cargo,
                    project: String::new(),
                    file: file.to_owned(),
                    line: index + 1,
                    id,
                });
            }
            _ => {}
        }
    }
}

fn golang(file: &str, text: &str, cases: &mut Vec<TestCase>) {
    for (index, line) in text.lines().enumerate() {
        let Some(rest) = line.strip_prefix("func ") else {
            continue;
        };
        let name = identifier(rest);
        // `TestX(t *testing.T)`; `Testify` is not a test, and `TestMain` takes `*testing.M`.
        let is_test = name
            .strip_prefix("Test")
            .is_some_and(|tail| !tail.starts_with(|c: char| c.is_lowercase()))
            && rest.contains("*testing.T)");
        if is_test {
            cases.push(TestCase {
                runner: Runner::Go,
                project: String::new(),
                file: file.to_owned(),
                line: index + 1,
                id: name.to_owned(),
            });
        }
    }
}

/// `def test_*` at the top of a module or directly inside a `class Test*`.
fn pytest(file: &str, text: &str, cases: &mut Vec<TestCase>) {
    let mut class: Option<&str> = None;
    let mut method_indent = None;
    for (index, line) in text.lines().enumerate() {
        let code = line.trim_start();
        if code.is_empty() || code.starts_with('#') {
            continue;
        }
        let indent = line.len() - code.len();
        if indent == 0 && !code.starts_with([')', ']', '@']) {
            class = code
                .strip_prefix("class ")
                .map(identifier)
                .filter(|name| name.starts_with("Test"));
            method_indent = None;
        }
        let Some(rest) = code
            .strip_prefix("async def ")
            .or_else(|| code.strip_prefix("def "))
        else {
            continue;
        };
        let name = identifier(rest);
        let id = match class {
            _ if !name.starts_with("test") => {
                if class.is_some() && indent > 0 {
                    method_indent.get_or_insert(indent);
                }
                continue;
            }
            None if indent == 0 => format!("{file}::{name}"),
            Some(class) if indent > 0 && *method_indent.get_or_insert(indent) == indent => {
                format!("{file}::{class}::{name}")
            }
            _ => continue,
        };
        cases.push(TestCase {
            runner: Runner::Pytest,
            project: String::new(),
            file: file.to_owned(),
            line: index + 1,
            id,
        });
    }
}
