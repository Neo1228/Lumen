//! Search, source control, worktree, model and question operations over a pipe pair.

use super::*;

fn call(pair: &mut Pair, op: &str, params: Value) -> Value {
    pair.link
        .call(op, params)
        .unwrap_or_else(|err| panic!("{op}: {err}"))
}

fn refused(pair: &mut Pair, op: &str, params: Value) -> String {
    match pair.link.call(op, params) {
        Ok(reply) => panic!("{op} should be refused: {reply}"),
        Err(err) => err,
    }
}

/// A repository with one commit, whose identity and hooks do not come from this machine.
fn repository(workspace: &Path) {
    git(workspace, &["init", "-q", "-b", "trunk"]);
    for (key, value) in [
        ("user.name", "test"),
        ("user.email", "test@localhost"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "no-hooks"),
        ("core.autocrlf", "false"),
    ] {
        git(workspace, &["config", key, value]);
    }
    git(workspace, &["add", "-A"]);
    git(workspace, &["commit", "-q", "-m", "first"]);
}

fn code_of(status: &Value, path: &str) -> String {
    status["files"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|file| file["path"] == path)
        .and_then(|file| file["code"].as_str())
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn search_finds_files_by_name_and_lines_by_content() {
    let (_dir, workspace, data_dir) = setup("search");
    std::fs::write(workspace.join(".env"), "main=secret\n").expect("secret");
    let mut pair = pair(&workspace, &data_dir);
    let files = call(&mut pair, "search_files", json!({"query": "mainrs"}));
    assert_eq!(files["paths"], json!(["src/main.rs"]), "{files}");

    let found = call(&mut pair, "search_text", json!({"query": "main"}));
    let matches = found["matches"].as_array().expect("matches");
    assert!(
        matches
            .iter()
            .any(|hit| hit["path"] == "src/main.rs" && hit["line"] == 1),
        "{found}"
    );
    assert!(
        matches.iter().all(|hit| hit["path"] != ".env"),
        "credential files are not searched: {found}"
    );
    let exact = call(
        &mut pair,
        "search_text",
        json!({"query": "MAIN", "case_sensitive": true}),
    );
    assert_eq!(exact["matches"], json!([]), "{exact}");
    let pattern = call(
        &mut pair,
        "search_text",
        json!({"query": "fn \\w+\\(", "regex": true}),
    );
    assert_eq!(pattern["matches"][0]["path"], "src/main.rs", "{pattern}");
    for op in ["search_files", "search_text"] {
        assert!(refused(&mut pair, op, json!({"query": "  "})).contains("required"));
    }
    pair.finish();
}

#[test]
fn changes_are_staged_unstaged_and_committed() {
    let (_dir, workspace, data_dir) = setup("commit");
    repository(&workspace);
    std::fs::write(workspace.join("README.md"), "# changed\n").expect("edit");
    std::fs::write(workspace.join("src/new.rs"), "fn new() {}\n").expect("new");
    let mut pair = pair(&workspace, &data_dir);
    let stage = |paths: &[&str]| json!({"paths": paths});

    call(&mut pair, "git_stage", stage(&["README.md"]));
    let status = call(&mut pair, "git_status", json!({}));
    assert_eq!(code_of(&status, "README.md"), "M ", "{status}");
    call(&mut pair, "git_unstage", stage(&["README.md"]));
    let status = call(&mut pair, "git_status", json!({}));
    assert_eq!(code_of(&status, "README.md"), " M", "{status}");

    let empty = refused(&mut pair, "git_commit", json!({"message": "nothing"}));
    assert!(!empty.is_empty());
    call(&mut pair, "git_stage", json!({"all": true}));
    assert!(refused(&mut pair, "git_commit", json!({"message": " "})).contains("required"));
    let commit = call(&mut pair, "git_commit", json!({"message": "second"}));
    assert_eq!(commit["subject"], "second");
    assert!(
        commit["commit"]
            .as_str()
            .is_some_and(|hash| !hash.is_empty())
    );
    let status = call(&mut pair, "git_status", json!({}));
    assert_eq!(status["files"], json!([]), "{status}");

    for outside in ["../x", "/etc/passwd"] {
        let err = refused(&mut pair, "git_stage", stage(&[outside]));
        assert!(err.contains("escapes"), "{err}");
    }
    // A name that looks like a pattern stays a name.
    let err = refused(&mut pair, "git_stage", stage(&["*.md"]));
    assert!(err.contains("*.md"), "{err}");
    pair.finish();
}

#[test]
fn files_are_unstaged_before_the_first_commit() {
    let (_dir, workspace, data_dir) = setup("unborn");
    git(&workspace, &["init", "-q"]);
    let mut pair = pair(&workspace, &data_dir);
    call(&mut pair, "git_stage", json!({"all": true}));
    call(&mut pair, "git_unstage", json!({"paths": ["README.md"]}));
    let status = call(&mut pair, "git_status", json!({}));
    assert_eq!(code_of(&status, "README.md"), "??", "{status}");
    call(&mut pair, "git_unstage", json!({"all": true}));
    let status = call(&mut pair, "git_status", json!({}));
    assert!(
        status["files"]
            .as_array()
            .is_some_and(|files| files.iter().all(|file| file["code"] == "??")),
        "{status}"
    );
    pair.finish();
}

#[test]
fn branches_are_listed_created_and_switched() {
    let (_dir, workspace, data_dir) = setup("branches");
    repository(&workspace);
    let mut pair = pair(&workspace, &data_dir);
    call(
        &mut pair,
        "git_switch",
        json!({"branch": "feature/x", "create": true}),
    );
    let listed = call(&mut pair, "git_branches", json!({}));
    assert_eq!(listed["current"], "feature/x", "{listed}");
    let names = listed["branches"].as_array().expect("branches");
    assert!(names.contains(&json!("trunk")), "{listed}");
    call(&mut pair, "git_switch", json!({"branch": "trunk"}));
    assert_eq!(
        call(&mut pair, "git_branches", json!({}))["current"],
        "trunk"
    );
    assert!(refused(&mut pair, "git_switch", json!({"branch": "--detach"})).contains("'-'"));
    assert!(!refused(&mut pair, "git_switch", json!({"branch": "absent"})).is_empty());
    pair.finish();
}

#[test]
fn a_worktree_is_created_listed_and_opened() {
    let (_dir, workspace, data_dir) = setup("worktrees");
    repository(&workspace);
    let mut pair = pair(&workspace, &data_dir);
    let created = call(
        &mut pair,
        "worktree_create",
        json!({"branch": "fix/totals"}),
    );
    let path = created["path"].as_str().expect("path").to_owned();
    assert!(path.ends_with("project-fix-totals"), "{path}");
    let listed = call(&mut pair, "worktrees", json!({}));
    let entries = listed["worktrees"].as_array().expect("worktrees");
    assert_eq!(entries.len(), 2, "{listed}");
    assert_eq!(entries[0]["main"], true);
    assert_eq!(entries[0]["active"], true);
    assert_eq!(entries[1]["branch"], "fix/totals");

    call(&mut pair, "open_workspace", json!({"path": path}));
    let listed = call(&mut pair, "worktrees", json!({}));
    assert_eq!(listed["worktrees"][1]["active"], true, "{listed}");
    let read = call(&mut pair, "read_file", json!({"path": "src/main.rs"}));
    assert_eq!(read["content"], "fn main() {}\n");
    assert!(!refused(&mut pair, "worktree_create", json!({"branch": "a b"})).is_empty());
    pair.finish();
}

#[test]
fn a_turn_runs_on_the_model_it_names() {
    let (_dir, workspace, data_dir) = setup("models");
    let mut pair = pair(&workspace, &data_dir);
    let listed = call(&mut pair, "models", json!({}));
    let ids: Vec<&str> = listed["models"]
        .as_array()
        .expect("models")
        .iter()
        .filter(|model| model["provider"] == "fake")
        .filter_map(|model| model["id"].as_str())
        .collect();
    assert!(
        ids.contains(&"scripted") && ids.contains(&"other"),
        "{listed}"
    );
    assert_eq!(listed["current"]["id"], "scripted");

    let mut request = prompt("which are you");
    request["model"] = json!({"provider": "fake", "id": "other"});
    request["effort"] = json!(lumen_provider::Effort::Low);
    let (end, events, _) = drive(&mut pair.link, "prompt", request, ApprovalDecision::Deny);
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text_of(&events), "other low");

    let mut request = prompt("which are you");
    request["model"] = json!({"provider": "nowhere", "id": "absent"});
    let (end, _, _) = drive(&mut pair.link, "prompt", request, ApprovalDecision::Deny);
    assert!(
        matches!(&end, TurnEnd::Failed(error) if error.contains("no model absent")),
        "{end:?}"
    );
    pair.finish();
}

/// Drive a turn, showing every approval request to `answer`.
fn drive_asking(
    link: &mut RemoteLink,
    text: &str,
    answer: &dyn Fn(&ApprovalRequest) -> ApprovalDecision,
) -> (TurnEnd, String) {
    let (cancel, detach) = (AtomicBool::new(false), AtomicBool::new(false));
    let mut events = Vec::new();
    let end = link.drive_turn(
        "prompt",
        prompt(text),
        &mut TurnHooks {
            approve: &|request| answer(&request),
            cancel: &cancel,
            detach: &detach,
            emit: &mut |event| events.push(event),
            started: &mut |_, _| {},
        },
    );
    (end, text_of(&events))
}

#[test]
fn a_question_reaches_the_client_and_its_typed_answer_reaches_the_agent() {
    let (_dir, workspace, data_dir) = setup("question");
    let mut pair = pair(&workspace, &data_dir);
    let (end, text) = drive_asking(&mut pair.link, "ask me", &|request| {
        let ApprovalKind::Questions(questions) = &request.kind else {
            return ApprovalDecision::Deny;
        };
        assert_eq!(questions[0].question, "Which database?");
        assert_eq!(questions[0].options[0].label, "SQLite");
        assert!(questions[0].allow_other);
        ApprovalDecision::Answers(vec![QuestionAnswer {
            id: questions[0].id.clone(),
            question: questions[0].question.clone(),
            answers: vec!["Postgres, the shared one".to_owned()],
        }])
    });
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text, "Postgres, the shared one");

    let (end, text) = drive_asking(&mut pair.link, "plan it", &|request| {
        assert_eq!(
            request.kind,
            ApprovalKind::PlanReview {
                markdown: "1. Add the table".to_owned()
            }
        );
        ApprovalDecision::Approve
    });
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(text, "Building.");
    pair.finish();
}

#[test]
fn a_commit_with_a_key_is_refused_without_naming_it() {
    let (_dir, workspace, data_dir) = setup("commit-secret");
    repository(&workspace);
    let key = format!("glpat-{}", "Ab3Cd5Ef7Gh9Jk2Lm4Np6");
    std::fs::write(workspace.join("k.txt"), format!("{key}\n")).expect("write");
    let mut pair = pair(&workspace, &data_dir);
    call(&mut pair, "git_stage", json!({"all": true}));
    for message in ["second", "with a key in it"] {
        let err = refused(&mut pair, "git_commit", json!({"message": message}));
        assert!(
            err.contains("k.txt:1 (gitlab-token)") && !err.contains(&key),
            "{err}"
        );
    }
    call(&mut pair, "git_unstage", json!({"all": true}));
    let message = format!("token {key}");
    let err = refused(&mut pair, "git_commit", json!({"message": message}));
    assert!(
        err.contains("commit message:1") && !err.contains(&key),
        "{err}"
    );
    pair.finish();
}
