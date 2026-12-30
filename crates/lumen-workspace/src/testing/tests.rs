use lumen_common::testutil::TestDir;

use super::*;

fn write(dir: &std::path::Path, name: &str, text: &str) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("scratch folder is writable");
    }
    std::fs::write(path, text).expect("scratch folder is writable");
}

fn status(report: &Report, cases: &[TestCase], id: &str) -> Option<Status> {
    let case = cases.iter().find(|case| case.id == id)?;
    report.index().of(case).map(|(status, _)| status)
}

#[test]
fn cargo_tests_are_found_in_source_and_read_from_output() {
    let dir = TestDir::with_prefix("lumen-testing", "cargo");
    write(&dir, "Cargo.toml", "[package]\n");
    write(
        &dir,
        "src/store/mod.rs",
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn saves() {}\n\n    #[tokio::test(flavor = \"current_thread\")]\n    #[ignore]\n    async fn loads() {}\n\n    fn helper() {}\n}\n",
    );
    write(&dir, "tests/cli.rs", "#[test] fn runs() {}\n");
    let cases = discover(&dir);
    let ids: Vec<(&str, usize)> = cases.iter().map(|c| (c.id.as_str(), c.line)).collect();
    assert_eq!(
        ids,
        [
            ("store::tests::saves", 4),
            ("store::tests::loads", 8),
            ("runs", 1)
        ]
    );
    let mut report = Report::new(Runner::Cargo);
    for line in [
        "test store::tests::saves ... FAILED",
        "test store::tests::loads ... ignored, slow",
        "test runs ... ok",
        "thread 'store::tests::saves' panicked at src/store/mod.rs:4:9:",
    ] {
        report.feed(line);
    }
    assert_eq!(
        status(&report, &cases, "store::tests::loads"),
        Some(Status::Skipped)
    );
    assert_eq!(status(&report, &cases, "runs"), Some(Status::Passed));
    let (state, at) = report.index().of(&cases[0]).expect("saves was named");
    assert_eq!(state, Status::Failed);
    assert_eq!(
        at.map(|at| (at.file.as_str(), at.line)),
        Some(("src/store/mod.rs", 4))
    );
    assert_eq!(
        command(Runner::Cargo, Scope::One(&cases[0]), &cases).as_deref(),
        Some("cargo test --workspace --no-fail-fast -- --exact \"store::tests::saves\"")
    );
}

#[test]
fn go_tests_are_found_in_source_and_read_from_output() {
    let dir = TestDir::with_prefix("lumen-testing", "go");
    write(&dir, "go.mod", "module local/app\n");
    write(
        &dir,
        "pkg/a_test.go",
        "func TestAdd(t *testing.T) {}\nfunc TestMain(m *testing.M) {}\nfunc Testify(t *testing.T) {}\nfunc TestSub(t *testing.T) {}\n",
    );
    let cases = discover(&dir);
    assert_eq!(
        cases.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["TestAdd", "TestSub"]
    );
    let mut report = Report::new(Runner::Go);
    for line in [
        r#"{"Action":"output","Package":"local/app/pkg","Test":"TestAdd/zero","Output":"    a_test.go:7: bad\n"}"#,
        r#"{"Action":"fail","Package":"local/app/pkg","Test":"TestAdd"}"#,
        r#"{"Action":"pass","Package":"local/app/other","Test":"TestSub"}"#,
    ] {
        report.feed(line);
    }
    assert_eq!(
        report
            .index()
            .of(&cases[0])
            .and_then(|(_, at)| at)
            .map(|at| at.line),
        Some(7)
    );
    assert_eq!(status(&report, &cases, "TestSub"), None);
    assert_eq!(
        command(Runner::Go, Scope::File("pkg/a_test.go"), &cases).as_deref(),
        Some("go test -json -run \"^(TestAdd|TestSub)$\" \"./pkg\"")
    );
}

#[test]
fn pytest_tests_are_found_in_source_and_read_from_output() {
    let dir = TestDir::with_prefix("lumen-testing", "pytest");
    write(&dir, "conftest.py", "");
    write(
        &dir,
        "tests/test_a.py",
        "def test_top():\n    def test_inner():\n        pass\n\nclass TestBox:\n    def setup(self):\n        pass\n\n    async def test_open(self):\n        pass\n\nclass Helper:\n    def test_no(self):\n        pass\n",
    );
    let cases = discover(&dir);
    assert_eq!(
        cases.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        [
            "tests/test_a.py::test_top",
            "tests/test_a.py::TestBox::test_open"
        ]
    );
    let mut report = Report::new(Runner::Pytest);
    for line in [
        "tests/test_a.py::test_top[1] PASSED                [ 25%]",
        "tests/test_a.py::test_top[2] FAILED                [ 50%]",
        "tests/test_a.py::TestBox::test_open SKIPPED (no)   [100%]",
        "_______________________ test_top[2] _______________________",
        "tests/test_a.py:2: in test_top",
    ] {
        report.feed(line);
    }
    let (state, at) = report.index().of(&cases[0]).expect("top was named");
    assert_eq!((state, at.map(|at| at.line)), (Status::Failed, Some(2)));
    assert_eq!(
        status(&report, &cases, "tests/test_a.py::TestBox::test_open"),
        Some(Status::Skipped)
    );
}

#[test]
fn names_a_shell_would_expand_are_refused() {
    for name in ["a\"; rm x", "$(touch x)", "`id`", "%PATH%", "-x.py"] {
        assert_eq!(quote(name), None, "{name}");
    }
    assert_eq!(quote("^TestA$").as_deref(), Some("\"^TestA$\""));
}

#[test]
fn matching_a_large_run_looks_at_each_outcome_once() {
    let mut report = Report::new(Runner::Cargo);
    let cases: Vec<TestCase> = (0..1000)
        .map(|n| {
            report.feed(&format!("test t{n} ... ok"));
            TestCase {
                runner: Runner::Cargo,
                project: String::new(),
                file: "src/lib.rs".into(),
                line: n + 1,
                id: format!("t{n}"),
            }
        })
        .collect();
    let index = report.index();
    assert!(cases.iter().all(|case| index.of(case).is_some()));
    assert_eq!(index.examined.get(), cases.len());
}

#[test]
fn projects_below_the_workspace_run_in_their_own_folder() {
    let dir = TestDir::with_prefix("lumen-testing", "nested");
    write(&dir, "backend/pyproject.toml", "");
    write(&dir, "backend/tests/test_a.py", "def test_a():\n    pass\n");
    write(&dir, "packages/api/go.mod", "module api\n");
    write(
        &dir,
        "packages/api/h/h_test.go",
        "func TestH(t *testing.T) {}\n",
    );
    write(&dir, "crates/core/Cargo.toml", "[package]\n");
    write(&dir, "crates/core/src/lib.rs", "#[test]\nfn c() {}\n");
    assert!(detected(&dir));
    let cases = discover(&dir);
    let found: Vec<(&str, &str, &str)> = cases
        .iter()
        .map(|c| (c.project.as_str(), c.file.as_str(), c.id.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "backend",
                "backend/tests/test_a.py",
                "tests/test_a.py::test_a"
            ),
            ("crates/core", "crates/core/src/lib.rs", "c"),
            ("packages/api", "packages/api/h/h_test.go", "TestH"),
        ]
    );
    assert_eq!(
        command(Runner::Go, Scope::File("packages/api/h/h_test.go"), &cases).as_deref(),
        Some("go test -json -run \"^(TestH)$\" \"./h\"")
    );
}
