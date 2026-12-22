use super::*;
use crate::accounts::{Account, Credential};
use crate::forge::{HostedReview, NewReview};
use crate::testserver::{Fake, Resp, Route, Seen};

const PR: &str = r#"{"pullRequestId":7,"title":"Add login","status":"active","isDraft":false,
  "mergeStatus":"succeeded","sourceRefName":"refs/heads/feat","targetRefName":"refs/heads/main",
  "repository":{"webUrl":"https://dev.azure.com/acme/proj/_git/app"},
  "createdBy":{"displayName":"Ada"},"lastMergeSourceCommit":{"commitId":"abc"}}"#;

fn client(fake: &Fake) -> AzureDevOpsClient {
    let cred = Credential {
        account: Account::default(),
        secret: "pat".into(),
    };
    AzureDevOpsClient::new(&format!("{}/acme", fake.base), "proj", "app", Some(&cred))
}

fn sent<'a>(seen: &'a [Seen], method: &str, needle: &str) -> &'a Seen {
    seen.iter()
        .find(|s| s.method == method && s.target.contains(needle))
        .unwrap_or_else(|| panic!("no {method} {needle} in {seen:?}"))
}

fn json_of(seen: &Seen) -> Value {
    serde_json::from_str(&seen.body).unwrap()
}

#[test]
fn create_sends_the_draft_flag() {
    let fake = Fake::start(vec![Route::new(
        "POST",
        "/pullrequests",
        vec![Resp::json(201, PR)],
    )]);
    client(&fake)
        .create(&NewReview {
            title: "Add login".into(),
            head: "feat".into(),
            base: Some("main".into()),
            draft: true,
            ..NewReview::default()
        })
        .unwrap();
    assert_eq!(json_of(&fake.seen()[0])["isDraft"], true);
}

#[test]
fn abandon_reactivate_and_draft_patch_the_pull_request() {
    let fake = Fake::start(vec![Route::new(
        "PATCH",
        "/pullrequests/7",
        vec![Resp::json(200, PR)],
    )]);
    let c = client(&fake);
    c.set_open(7, false).unwrap();
    c.set_open(7, true).unwrap();
    c.set_draft(7, false).unwrap();
    let bodies: Vec<Value> = fake.seen().iter().map(json_of).collect();
    assert_eq!(bodies[0]["status"], "abandoned");
    assert_eq!(bodies[1]["status"], "active");
    assert_eq!(bodies[2]["isDraft"], false);
    assert!(c.update_branch(7).is_err() && !c.capabilities().update_branch);
}

#[test]
fn file_threads_resolve_reply_and_file_comments_use_the_thread_api() {
    let threads = r#"{"value":[
      {"id":3,"status":"active","threadContext":{"filePath":"/src/a.rs","rightFileStart":{"line":12,"offset":1}},
       "comments":[{"id":1,"content":"why?","author":{"displayName":"Bob"},"publishedDate":"t1","commentType":"text"},
                   {"id":2,"content":"because","author":{"displayName":"Ada"},"publishedDate":"t2","commentType":"text"}]},
      {"id":4,"status":"fixed","threadContext":{"filePath":"/src/b.rs"},
       "comments":[{"id":1,"content":"file note","author":{"displayName":"Bob"},"commentType":"text"}]},
      {"id":5,"status":"active","comments":[{"id":1,"content":"general","commentType":"text"}]}]}"#;
    let fake = Fake::start(vec![
        Route::new(
            "GET",
            "/pullrequests/7/threads",
            vec![Resp::json(200, threads)],
        ),
        Route::new("PATCH", "/threads/3", vec![Resp::json(200, "{}")]),
        Route::new("POST", "/threads/3/comments", vec![Resp::json(201, "{}")]),
        Route::new(
            "POST",
            "/pullrequests/7/threads",
            vec![Resp::json(201, "{}")],
        ),
        Route::new("GET", "/pullrequests/7", vec![Resp::json(200, PR)]),
    ]);
    let c = client(&fake);
    let found = c.pr_threads(7).unwrap();
    assert_eq!(found.head_oid, "abc");
    assert_eq!(
        found.threads.len(),
        2,
        "the general thread is not a file thread"
    );
    assert_eq!(
        (
            found.threads[0].path.as_str(),
            found.threads[0].line,
            found.threads[0].comments.len()
        ),
        ("src/a.rs", Some(12), 2)
    );
    assert!(!found.threads[0].resolved && found.threads[1].resolved);

    c.resolve_thread(7, "3", true).unwrap();
    c.resolve_thread(7, "3", false).unwrap();
    c.thread_reply(7, "3", "ok").unwrap();
    c.file_comment(7, "abc", "src/b.rs", "note").unwrap();
    let seen = fake.seen();
    let patches: Vec<Value> = seen
        .iter()
        .filter(|s| s.method == "PATCH")
        .map(json_of)
        .collect();
    assert_eq!(
        (patches[0]["status"].as_str(), patches[1]["status"].as_str()),
        (Some("fixed"), Some("active"))
    );
    assert_eq!(
        json_of(sent(&seen, "POST", "/threads/3/comments"))["parentCommentId"],
        1
    );
    let file = seen
        .iter()
        .rfind(|s| s.method == "POST" && s.target.contains("/pullrequests/7/threads"))
        .map(json_of)
        .unwrap();
    assert_eq!(file["threadContext"]["filePath"], "/src/b.rs");
}

#[test]
fn edit_and_iteration_files() {
    let fake = Fake::start(vec![
        Route::new("PATCH", "/pullrequests/7", vec![Resp::json(200, PR)]),
        Route::new(
            "POST",
            "/pullrequests/7/labels",
            vec![Resp::json(200, "{}")],
        ),
        Route::new(
            "DELETE",
            "/pullrequests/7/labels/old",
            vec![Resp::json(200, "{}")],
        ),
        Route::new(
            "GET",
            "/iterations/2/changes",
            vec![Resp::json(
                200,
                r#"{"changeEntries":[{"changeType":"edit","item":{"path":"/src/a.rs"}},{"changeType":"add","item":{"path":"/n.rs"}}]}"#,
            )],
        ),
        Route::new(
            "GET",
            "/pullrequests/7/iterations",
            vec![Resp::json(200, r#"{"value":[{"id":1},{"id":2}]}"#)],
        ),
    ]);
    let c = client(&fake);
    c.edit(
        7,
        &PrEdit {
            title: Some("T".into()),
            body: Some("B".into()),
            add_labels: vec!["ui".into()],
            remove_labels: vec!["old".into()],
            ..PrEdit::default()
        },
    )
    .unwrap();
    let seen = fake.seen();
    let patch = json_of(sent(&seen, "PATCH", "/pullrequests/7"));
    assert_eq!(
        (patch["title"].as_str(), patch["description"].as_str()),
        (Some("T"), Some("B"))
    );
    assert_eq!(json_of(sent(&seen, "POST", "/labels"))["name"], "ui");
    assert!(
        c.edit(
            7,
            &PrEdit {
                add_assignees: vec!["x".into()],
                ..PrEdit::default()
            }
        )
        .is_err()
    );
    let files = c.pr_files(7).unwrap();
    assert_eq!(
        files
            .iter()
            .map(|f| (f.path.as_str(), f.status.as_str()))
            .collect::<Vec<_>>(),
        [("src/a.rs", "modified"), ("n.rs", "added")]
    );
}

#[test]
fn check_log_reads_the_failed_timeline_record_log() {
    let fake = Fake::start(vec![
        Route::new(
            "GET",
            "/builds/55/timeline",
            vec![Resp::json(
                200,
                r#"{"records":[{"result":"succeeded","log":{"id":3}},{"result":"failed","log":{"id":9}},{"result":"skipped"}]}"#,
            )],
        ),
        Route::new(
            "GET",
            "/builds/55/logs/9",
            vec![Resp::json(200, "step\nfatal: boom\n")],
        ),
    ]);
    let c = client(&fake);
    let log = c
        .check_log("https://dev.azure.com/acme/proj/_build/results?buildId=55&view=logs")
        .unwrap();
    assert_eq!(log, "step\nfatal: boom");
    assert!(c.check_log("https://ci.test/x").is_err());
}
