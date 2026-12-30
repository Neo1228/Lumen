//! Which changed files of a result are tests or decide what a check runs.

/// Whether a changed path looks like a test.
pub(super) fn is_test(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    parts
        .iter()
        .any(|part| matches!(*part, "tests" | "test" | "__tests__" | "spec"))
        || name == "tests.rs"
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || ["_test", "_tests", "_spec", "Test", "Tests"]
            .iter()
            .any(|suffix| stem.ends_with(suffix))
}

/// Whether a changed path decides what a check runs or which tests there are. `commands`:
/// the words the task's gates run.
pub(super) fn is_check_file(path: &str, commands: &[&String]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        "Makefile"
            | "makefile"
            | "GNUmakefile"
            | "package.json"
            | "justfile"
            | "Justfile"
            | "conftest.py"
            | "pytest.ini"
            | "tox.ini"
            | "build.rs"
    ) || ["jest.config.", "vitest.config.", "playwright.config."]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || path == ".gitlab-ci.yml"
        || path.ends_with(".config/nextest.toml")
        || path.starts_with(".github/workflows/")
        || commands
            .iter()
            .any(|word| word.strip_prefix("./").unwrap_or(word) == path)
}

/// Whether a line is the attribute that makes a function a test.
fn marks_test(line: &str) -> bool {
    line == "#[test]"
        || line.starts_with("#[") && (line.contains("::test]") || line.contains("::test("))
}

/// The test functions of formatted Rust source, each with its attributes: the body ends at
/// the closing brace indented like the function.
fn rust_tests(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let Some(line) = lines.get(at) else { break };
        if !line.trim_start().starts_with("#[") {
            at += 1;
            continue;
        }
        let start = at;
        let mut test = false;
        while let Some(line) = lines.get(at).map(|line| line.trim())
            && (line.starts_with("#[") || line.starts_with("//"))
        {
            test |= marks_test(line);
            at += 1;
        }
        let Some(function) = lines.get(at).filter(|_| test) else {
            continue;
        };
        let indent = &function[..function.len() - function.trim_start().len()];
        let closing = format!("{indent}}}");
        let end = lines
            .iter()
            .skip(at)
            .position(|line| *line == closing)
            .map_or(lines.len(), |offset| at + offset + 1);
        let body: Vec<&str> = lines
            .iter()
            .take(end)
            .skip(start)
            .map(|line| line.trim())
            .collect();
        found.push(body.join("\n"));
        at = end;
    }
    found
}

/// Whether a `#[test]` function of `before` is gone or reads differently in `after`.
pub(super) fn rust_tests_rewritten(before: &str, after: &str) -> bool {
    let mut kept = rust_tests(after);
    rust_tests(before).iter().any(|test| {
        let found = kept.iter().position(|other| other == test);
        found.map(|at| kept.swap_remove(at)).is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_and_check_files_are_told_from_the_rest() {
        for path in [
            "tests/a.rs",
            "src/tests.rs",
            "web/a.test.ts",
            "test_a.py",
            "FooTest.java",
            "pkg/a_test.go",
        ] {
            assert!(is_test(path), "{path}");
        }
        for path in ["src/a.rs", "latest.py", "docs/testing.md"] {
            assert!(!is_test(path), "{path}");
        }
        let script = "./check.sh".to_owned();
        assert!(is_check_file("check.sh", &[&script]));
        for path in [
            "web/package.json",
            "conftest.py",
            "pytest.ini",
            "tox.ini",
            "web/jest.config.js",
            "vitest.config.ts",
            "playwright.config.ts",
            ".config/nextest.toml",
            "crates/a/build.rs",
        ] {
            assert!(is_check_file(path, &[]), "{path}");
        }
        assert!(!is_check_file("src/main.rs", &[&script]));
    }

    #[test]
    fn a_removed_or_edited_inline_test_is_seen_and_other_edits_are_not() {
        let before =
            "fn a() {}\n\nmod t {\n    #[test]\n    fn one() {\n        assert!(a());\n    }\n}\n";
        let moved =
            "fn a() { b() }\n\n#[test]\nfn one() {\n    assert!(a());\n}\n#[test]\nfn two() {\n}\n";
        assert!(!rust_tests_rewritten(before, moved));
        for after in [
            "fn a() {}\n".to_owned(),
            before.replace("assert!(a());", "let _ = a();"),
            before.replace("#[test]\n", "#[test]\n    #[ignore]\n"),
        ] {
            assert!(rust_tests_rewritten(before, &after), "{after}");
        }
    }
}
