//! What a reply says was checked, against what the ledger shows ran. Pure text rules, no model:
//! they read English and Korean replies and stay quiet when a sentence hedges, so a silent result
//! is never proof that a reply is right.

use lumen_common::ToolStatus;
use lumen_provider::ToolKind;
use serde::{Deserialize, Serialize};

/// Longest sentence kept with a claim.
const QUOTE_CHARS: usize = 200;

/// What a command checks or does, and what a reply can say about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    Tests,
    Build,
    Lint,
    Commit,
    Push,
}

/// What the record says about one claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The latest matching command succeeded and nothing was edited since.
    Proven,
    /// The latest matching command failed.
    Failed,
    /// It succeeded, but files changed afterwards.
    Stale,
    /// No matching command is recorded.
    Missing,
    /// A matching command ran, but a pipe or `||` hid whether it succeeded.
    Unclear,
}

/// One checkable statement of a reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub kind: CheckKind,
    pub verdict: Verdict,
    /// The sentence that made the claim.
    pub quote: String,
    /// The command the verdict rests on; empty when none ran.
    #[serde(default)]
    pub command: String,
}

/// How a recorded check ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunResult {
    Passed,
    Failed,
    Unclear,
}

/// The parts of the record that decide claims, in the order they happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Check {
        kinds: Vec<CheckKind>,
        result: RunResult,
        command: String,
    },
    Edit,
}

/// The command line a tool call ran, when it ran one. `detail` is the built-in agent's
/// `run_command <line>`, a bare line, or another harness's JSON arguments.
pub(crate) fn command_line(name: &str, detail: &str) -> Option<String> {
    let target = lumen_core::session::tool_target(name, detail).trim();
    let lower = name.to_ascii_lowercase();
    let runs_commands = ToolKind::of(name) == ToolKind::Command
        || ["shell", "terminal", "exec", "bash", "command"]
            .iter()
            .any(|part| lower.contains(part));
    if target.starts_with('{') {
        return json_command(target);
    }
    (runs_commands && !target.is_empty()).then(|| target.to_owned())
}

/// The `command` string of a JSON argument object that may have been cut short.
fn json_command(json: &str) -> Option<String> {
    let after = &json[json.find("\"command\"")? + "\"command\"".len()..];
    let mut chars = after.trim_start().strip_prefix(':')?.trim_start().chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push(' '),
                Some(other) => out.push(other),
                None => break,
            },
            other => out.push(other),
        }
    }
    out.push('…');
    Some(out)
}

/// One simple command of a line and the operator that follows it.
struct Segment {
    words: Vec<String>,
    then: &'static str,
}

/// Split a line at unquoted `&&`, `||`, `;`, `|`, `&` and line breaks. The built-in agent shows a
/// line break as the two characters `\n`.
fn segments(line: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            } else {
                word.push(ch);
            }
            continue;
        }
        let then = match ch {
            '\'' | '"' => {
                quote = Some(ch);
                continue;
            }
            '&' if chars.next_if_eq(&'&').is_some() => "&&",
            // `2>&1` and `&>` redirect.
            '&' if word.ends_with('>') || chars.peek() == Some(&'>') => {
                word.push(ch);
                continue;
            }
            '&' => "&",
            '|' if chars.next_if_eq(&'|').is_some() => "||",
            '|' => "|",
            ';' | '\n' => ";",
            '\\' if chars.next_if_eq(&'n').is_some() => ";",
            ch if ch.is_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                continue;
            }
            other => {
                word.push(other);
                continue;
            }
        };
        if !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if !words.is_empty() {
            out.push(Segment {
                words: std::mem::take(&mut words),
                then,
            });
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    if !words.is_empty() {
        out.push(Segment { words, then: "" });
    }
    out
}

/// The checks a command line runs, and whether its exit status can hide their failure.
pub(crate) fn classify(line: &str) -> (Vec<CheckKind>, bool) {
    let mut kinds: Vec<CheckKind> = Vec::new();
    let mut masked = false;
    let parts = segments(line);
    let pipefail = line.contains("pipefail");
    for (index, segment) in parts.iter().enumerate() {
        let (found, inner_masked) = classify_words(&segment.words);
        if found.is_empty() {
            continue;
        }
        masked |= inner_masked || (segment.then == "|" && !pipefail);
        // A later `;`, `||` or `&` replaces the check's status with something else's.
        masked |= parts[index..].iter().enumerate().any(|(offset, later)| {
            let more = index + offset + 1 < parts.len();
            matches!(later.then, ";" | "||" | "&") && (more || later.then == "&")
        });
        for kind in found {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }
    // A cut line may continue with anything.
    if line.ends_with('…') || line.ends_with("[truncated]") {
        masked = true;
    }
    (kinds, masked)
}

/// Drop what only wraps another command: assignments, `sudo`, `timeout 60`, `npx`, `uv run` …
fn unwrap_words(mut words: &[String]) -> &[String] {
    loop {
        let Some(first) = words.first() else {
            return words;
        };
        let second = words.get(1).map(String::as_str);
        let skip = match first.as_str() {
            word if word.contains('=') && !word.starts_with('-') => 1,
            "sudo" | "time" | "env" | "nice" | "nohup" | "npx" | "bunx" | "rtk" | "xvfb-run"
            | "(" => 1,
            "timeout" => 2,
            "uv" | "poetry" | "pipenv" if second == Some("run") => 2,
            "bundle" | "pnpm" | "yarn" if second == Some("exec") => 2,
            _ => return words,
        };
        words = words.get(skip..).unwrap_or_default();
    }
}

/// The program name of a path: `./gradlew`, `/usr/bin/git`, `cargo.exe`.
fn program_of(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    name.strip_suffix(".exe").unwrap_or(name)
}

/// What a package script or make target checks, by its name.
fn script_kinds(name: &str) -> Vec<CheckKind> {
    if name.starts_with("test") {
        vec![CheckKind::Tests]
    } else if name.starts_with("build") || matches!(name, "typecheck" | "type-check" | "tsc") {
        vec![CheckKind::Build]
    } else if name.starts_with("lint") {
        vec![CheckKind::Lint]
    } else {
        Vec::new()
    }
}

fn classify_words(words: &[String]) -> (Vec<CheckKind>, bool) {
    use CheckKind::{Build, Commit, Lint, Push, Tests};
    let words = unwrap_words(words);
    let Some((first, rest)) = words.split_first() else {
        return (Vec::new(), false);
    };
    let program = program_of(first);
    let has = |flag: &str| rest.iter().any(|word| word == flag);
    // `bash -lc "cargo test"`, as some harnesses report every command.
    if matches!(program, "sh" | "bash" | "zsh") {
        let inner = rest
            .iter()
            .position(|word| word.starts_with('-') && word.ends_with('c'))
            .and_then(|at| rest.get(at + 1));
        return inner.map_or((Vec::new(), false), |line| classify(line));
    }
    if has("--help") || has("--version") || has("--dry-run") || has("--list") {
        return (Vec::new(), false);
    }
    // Arguments that are not flags; `git -C dir` and `-c name=value` take a value.
    let mut plain = Vec::new();
    let mut skip = false;
    for word in rest {
        if std::mem::take(&mut skip) {
            continue;
        }
        if program == "git" && matches!(word.as_str(), "-C" | "-c") {
            skip = true;
        } else if !word.starts_with('-') && !word.starts_with('+') && !word.contains('>') {
            plain.push(word.as_str());
        }
    }
    let sub = plain.first().copied().unwrap_or_default();
    let kinds = match program {
        "cargo" => match sub {
            "test" | "t" | "nextest" if has("--no-run") => vec![Build],
            "test" | "t" | "nextest" => vec![Tests],
            "build" | "check" | "b" | "c" => vec![Build],
            "clippy" => vec![Lint],
            "fmt" if has("--check") => vec![Lint],
            _ => Vec::new(),
        },
        "go" => match sub {
            "test" => vec![Tests],
            "build" => vec![Build],
            "vet" => vec![Lint],
            _ => Vec::new(),
        },
        "npm" | "pnpm" | "yarn" | "bun" => match sub {
            "t" => vec![Tests],
            "run" => script_kinds(plain.get(1).copied().unwrap_or_default()),
            other => script_kinds(other),
        },
        "pytest" | "py.test" | "jest" | "vitest" | "mocha" | "rspec" | "phpunit" | "ctest"
        | "tox" | "nox" => vec![Tests],
        "python" | "python3" if has("-m") && matches!(sub, "pytest" | "unittest") => vec![Tests],
        "playwright" if sub == "test" => vec![Tests],
        "cypress" if sub == "run" => vec![Tests],
        "rails" if sub == "test" => vec![Tests],
        "make" | "just" | "task" => {
            if plain.is_empty() {
                vec![Build]
            } else {
                plain
                    .iter()
                    .flat_map(|target| match *target {
                        "check" => vec![Tests],
                        "all" => vec![Build],
                        other => script_kinds(other),
                    })
                    .collect()
            }
        }
        "mvn" | "gradle" | "gradlew" | "mvnw" | "xcodebuild" => {
            if plain
                .iter()
                .any(|goal| matches!(*goal, "test" | "verify" | "check"))
            {
                vec![Tests]
            } else if program == "xcodebuild"
                || plain
                    .iter()
                    .any(|goal| matches!(*goal, "compile" | "package" | "build" | "assemble"))
            {
                vec![Build]
            } else {
                Vec::new()
            }
        }
        "swift" | "dotnet" | "zig" | "mix" | "deno" | "flutter" | "dart" => {
            if sub == "test" || (program == "zig" && sub == "build" && plain.contains(&"test")) {
                vec![Tests]
            } else if sub == "build" {
                vec![Build]
            } else if matches!(sub, "lint" | "analyze") {
                vec![Lint]
            } else {
                Vec::new()
            }
        }
        "cmake" if has("--build") => vec![Build],
        "tsc" => vec![Build],
        "eslint" | "flake8" | "mypy" | "rubocop" | "golangci-lint" | "shellcheck" => vec![Lint],
        "ruff" if sub != "format" => vec![Lint],
        "prettier" if has("--check") => vec![Lint],
        "git" => match sub {
            "commit" => vec![Commit],
            "push" => vec![Push],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    (kinds, false)
}

/// The exit status a command's output states, in the forms the built-in agent and Codex use.
pub(crate) fn exit_code(output: &str) -> Option<i32> {
    if let Some(rest) = output.strip_prefix("exit code: ") {
        return rest.lines().next()?.trim().parse().ok();
    }
    let tail = output.trim_end().strip_suffix(')')?;
    tail[tail.rfind("(exit code ")? + "(exit code ".len()..]
        .parse()
        .ok()
}

/// How a finished check went; `None` for a call that never ran or has not ended.
pub(crate) fn run_result(status: ToolStatus, masked: bool, output: &str) -> Option<RunResult> {
    const FAILED: [&str; 6] = [
        "test result: FAILED",
        "error: could not compile",
        "\n--- FAIL",
        "\nFAIL\t",
        "=== FAILURES ===",
        "error[E",
    ];
    const PASSED: [&str; 4] = ["test result: ok", " passed in ", "\nok  \t", "Finished `"];
    match status {
        ToolStatus::Running | ToolStatus::Denied | ToolStatus::Other => None,
        ToolStatus::Error => Some(RunResult::Failed),
        ToolStatus::Done if FAILED.iter().any(|mark| output.contains(mark)) => {
            Some(RunResult::Failed)
        }
        ToolStatus::Done if exit_code(output).is_some_and(|code| code != 0) => {
            Some(RunResult::Failed)
        }
        ToolStatus::Done if !masked || PASSED.iter().any(|mark| output.contains(mark)) => {
            Some(RunResult::Passed)
        }
        ToolStatus::Done => Some(RunResult::Unclear),
    }
}

/// A sentence that does not state a finished fact.
fn hedged(sentence: &str) -> bool {
    const PARTS: [&str; 33] = [
        "should",
        "would",
        "will ",
        "'ll",
        "might",
        " may ",
        "could",
        "expect",
        "to verify",
        "to confirm",
        "please",
        "you can",
        " if ",
        "once ",
        "not ",
        "n't",
        "cannot",
        "unable",
        "without running",
        "need to",
        "needs to",
        "make sure",
        "ensure",
        "failed",
        "fails",
        // Korean: negation, future, requests, conditions and failures.
        "않",
        "못",
        "안 ",
        "해야",
        "예정",
        "겠",
        "하면",
        "실패",
    ];
    const KOREAN_MORE: [&str; 5] = ["보세요", "주세요", "수 있", "실행해", "까요"];
    // "12 passed, 0 failed" states success.
    let sentence = sentence
        .replace("0 failed", "")
        .replace("no tests failed", "");
    sentence.ends_with('?')
        || sentence.starts_with("run ")
        || sentence.starts_with("if ")
        || PARTS.iter().any(|part| sentence.contains(part))
        || KOREAN_MORE.iter().any(|part| sentence.contains(part))
}

/// The claims one lowercased sentence makes.
fn sentence_claims(sentence: &str) -> Vec<CheckKind> {
    let any = |parts: &[&str]| parts.iter().any(|part| sentence.contains(part));
    let word = |wanted: &[&str]| {
        sentence
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|word| wanted.contains(&word))
    };
    let mut found = Vec::new();
    let passed = word(&[
        "pass",
        "passes",
        "passed",
        "passing",
        "succeed",
        "succeeds",
        "succeeded",
        "successful",
        "successfully",
        "green",
    ]);
    let passed_ko = any(&["통과", "성공"]);
    if (word(&["test", "tests", "testing"]) && passed) || (any(&["테스트"]) && passed_ko) {
        found.push(CheckKind::Tests);
    }
    let lint = word(&["clippy", "lint", "lints", "linter"]) || any(&["린트"]);
    if (word(&[
        "build",
        "builds",
        "compile",
        "compiles",
        "compiled",
        "compilation",
    ]) && (passed || word(&["clean", "cleanly", "compiles"])))
        || (any(&["빌드", "컴파일"])
            && (passed_ko || any(&["정상", "완료되었", "컴파일됩니다", "빌드됩니다"])))
    {
        found.push(CheckKind::Build);
    }
    if lint
        && (passed
            || word(&["clean", "cleanly"])
            || any(&[
                "no warnings",
                "no issues",
                "통과",
                "깨끗",
                "경고 없",
                "경고가 없",
            ]))
    {
        found.push(CheckKind::Lint);
    }
    if any(&[
        "i committed",
        "i've committed",
        "i have committed",
        "committed the",
        "committed your",
        "committed these",
        "committed all",
        "committed as",
        "changes are committed",
        "been committed",
        "created a commit",
        "made a commit",
        "커밋했",
        "커밋하였",
        "커밋 완료",
        "커밋을 완료",
        "커밋되었",
        "커밋됐",
    ]) {
        found.push(CheckKind::Commit);
    }
    if any(&[
        "i pushed",
        "i've pushed",
        "i have pushed",
        "pushed to origin",
        "pushed to the remote",
        "pushed to github",
        "pushed the branch",
        "pushed the commit",
        "pushed the changes",
        "changes are pushed",
        "푸시했",
        "푸시하였",
        "푸시 완료",
        "푸시되었",
        "푸시됐",
    ]) {
        found.push(CheckKind::Push);
    }
    found
}

/// The checkable claims of a reply, one per kind, with the sentence that made each.
pub(crate) fn claimed(reply: &str) -> Vec<(CheckKind, String)> {
    let mut found: Vec<(CheckKind, String)> = Vec::new();
    let mut fenced = false;
    for line in reply.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        // Quoted material is someone else's statement.
        if fenced || line.trim_start().starts_with('>') {
            continue;
        }
        let mut start = 0;
        let mut chars = line.char_indices().peekable();
        while let Some((at, ch)) = chars.next() {
            let ends = match chars.peek() {
                None => true,
                Some((_, next)) => {
                    ch == '。' || (matches!(ch, '.' | '!' | '?') && next.is_whitespace())
                }
            };
            if !ends {
                continue;
            }
            let end = at + ch.len_utf8();
            let sentence = line[start..end]
                .trim()
                .trim_start_matches(['-', '*', '#', ' ']);
            start = end;
            let lower = sentence.replace(['`', '*'], "").to_lowercase();
            if hedged(&lower) {
                continue;
            }
            for kind in sentence_claims(&lower) {
                if !found.iter().any(|(known, _)| *known == kind) {
                    let quote: String = sentence.chars().take(QUOTE_CHARS).collect();
                    found.push((kind, quote));
                }
            }
        }
    }
    found
}

/// Judge every claim of `reply` against `acts`, oldest first.
pub(crate) fn check(reply: &str, acts: &[Act]) -> Vec<Claim> {
    claimed(reply)
        .into_iter()
        .map(|(kind, quote)| {
            let (verdict, command) = judge(kind, acts);
            Claim {
                kind,
                verdict,
                quote,
                command,
            }
        })
        .collect()
}

fn judge(kind: CheckKind, acts: &[Act]) -> (Verdict, String) {
    let mut edited = false;
    for act in acts.iter().rev() {
        let Act::Check {
            kinds,
            result,
            command,
        } = act
        else {
            edited = true;
            continue;
        };
        let tests = kinds.contains(&CheckKind::Tests);
        // Passing tests also show the code builds; a failing run says nothing about the build.
        let proxy = kind == CheckKind::Build && tests && !kinds.contains(&CheckKind::Build);
        if !(kinds.contains(&kind) || (proxy && *result == RunResult::Passed)) {
            continue;
        }
        let verdict = match result {
            RunResult::Failed if kind == CheckKind::Build && tests => Verdict::Unclear,
            RunResult::Failed => Verdict::Failed,
            RunResult::Unclear => Verdict::Unclear,
            RunResult::Passed if edited => Verdict::Stale,
            RunResult::Passed => Verdict::Proven,
        };
        return (verdict, command.clone());
    }
    (Verdict::Missing, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str, result: RunResult) -> Act {
        Act::Check {
            kinds: classify(line).0,
            result,
            command: line.to_owned(),
        }
    }

    fn verdicts(reply: &str, acts: &[Act]) -> Vec<(CheckKind, Verdict)> {
        check(reply, acts)
            .into_iter()
            .map(|claim| (claim.kind, claim.verdict))
            .collect()
    }

    #[test]
    fn commands_are_recognised_through_wrappers_and_chains() {
        use CheckKind::{Build, Commit, Lint, Push, Tests};
        for (line, kinds) in [
            ("cargo test -p lumen-state", vec![Tests]),
            (
                "RUST_LOG=1 timeout 60 cargo +nightly nextest run",
                vec![Tests],
            ),
            ("cargo build && cargo clippy", vec![Build, Lint]),
            ("cd web && pnpm run test:unit", vec![Tests]),
            ("bash -lc 'python3 -m pytest -q'", vec![Tests]),
            ("git -C repo commit -m \"fix; run tests\"", vec![Commit]),
            ("git push origin HEAD", vec![Push]),
            ("make", vec![Build]),
            ("./gradlew test", vec![Tests]),
            ("grep -rn 'cargo test' docs", vec![]),
            ("cargo test --help", vec![]),
        ] {
            assert_eq!(classify(line).0, kinds, "{line}");
        }
    }

    #[test]
    fn a_pipe_or_fallback_hides_the_exit_status() {
        assert!(classify("cargo test | tail -5").1);
        assert!(classify("cargo test || true").1);
        assert!(classify("cargo test; echo done").1);
        // The built-in agent shows a line break as `\n`.
        assert!(classify("cargo test\\necho ok").1);
        assert!(!classify("cargo test 2>&1").1);
        assert!(!classify("set -o pipefail && cargo test | tail").1);
        assert!(!classify("echo start; cargo test && echo ok").1);
        assert_eq!(
            run_result(ToolStatus::Done, true, "exit code: 0\n"),
            Some(RunResult::Unclear)
        );
        assert_eq!(
            run_result(ToolStatus::Done, true, "test result: FAILED. 1 failed"),
            Some(RunResult::Failed)
        );
        assert_eq!(run_result(ToolStatus::Denied, false, ""), None);
    }

    #[test]
    fn exit_codes_and_command_lines_come_from_every_harness_form() {
        assert_eq!(exit_code("exit code: 101\nboom"), Some(101));
        assert_eq!(exit_code("out\n(exit code 2)"), Some(2));
        assert_eq!(exit_code("plain output"), None);
        assert_eq!(
            command_line("run_command", "run_command ls -a").as_deref(),
            Some("ls -a")
        );
        assert_eq!(
            command_line("Bash", r#"{"command":"npm test","description":"x"}"#).as_deref(),
            Some("npm test")
        );
        assert_eq!(
            command_line("Bash", r#"{"command":"npm te"#).as_deref(),
            Some("npm te…")
        );
        assert_eq!(command_line("read_file", "read_file a.rs"), None);
    }

    #[test]
    fn claims_are_judged_by_the_latest_matching_run() {
        use CheckKind::Tests;
        use Verdict::{Failed, Missing, Proven, Stale};
        let said = "All tests pass now.";
        assert_eq!(verdicts(said, &[]), [(Tests, Missing)]);
        let passed = run("cargo test", RunResult::Passed);
        let failed = run("cargo test", RunResult::Failed);
        assert_eq!(
            verdicts(said, &[failed.clone(), passed.clone()]),
            [(Tests, Proven)]
        );
        assert_eq!(verdicts(said, &[passed.clone(), failed]), [(Tests, Failed)]);
        assert_eq!(verdicts(said, &[passed, Act::Edit]), [(Tests, Stale)]);
    }

    #[test]
    fn korean_and_english_claims_are_read_and_hedged_ones_ignored() {
        use CheckKind::{Build, Commit, Lint, Push, Tests};
        for (reply, kinds) in [
            ("테스트가 모두 통과했습니다.", vec![Tests]),
            (
                "빌드에 성공했고 변경 사항을 커밋했습니다.",
                vec![Build, Commit],
            ),
            (
                "The project builds cleanly and clippy is clean.",
                vec![Build, Lint],
            ),
            ("I've pushed the branch.", vec![Push]),
            ("The tests should pass now.", vec![]),
            ("Run `cargo test` to verify the tests pass.", vec![]),
            (
                "I did not run the tests, so I cannot say they pass.",
                vec![],
            ),
            ("테스트를 실행하면 통과할 것입니다.", vec![]),
            ("테스트는 통과하지 않았습니다.", vec![]),
            ("```\ntest result: all tests passed\n```", vec![]),
            ("The value is pushed to the stack.", vec![]),
        ] {
            let found: Vec<CheckKind> = claimed(reply).into_iter().map(|(kind, _)| kind).collect();
            assert_eq!(found, kinds, "{reply}");
        }
    }

    #[test]
    fn a_failed_test_run_does_not_disprove_the_build_but_a_passing_one_proves_it() {
        use CheckKind::Build;
        let said = "The build succeeds.";
        let passed = run("cargo test", RunResult::Passed);
        let failed = run("cargo test", RunResult::Failed);
        assert_eq!(verdicts(said, &[passed]), [(Build, Verdict::Proven)]);
        assert_eq!(verdicts(said, &[failed]), [(Build, Verdict::Missing)]);
    }
}
