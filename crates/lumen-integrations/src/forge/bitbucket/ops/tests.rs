use super::*;
use crate::accounts::{Account, Credential};
use crate::forge::{HostedReview, NewReview};
use crate::testserver::{Fake, Resp, Route, Seen};

const PR: &str = r#"{"id":7,"title":"Add login","state":"OPEN","draft":false,
  "description":"Body text","author":{"display_name":"Ada"},
  "links":{"html":{"href":"https://bitbucket.org/acme/app/pull-requests/7"}},
  "source":{"branch":{"name":"feat/login"},"commit":{"hash":"abc123"}},
  "destination":{"branch":{"name":"main"}}}"#;

fn client(fake: &Fake) -> BitbucketClient {
    let cred = Credential {
        account: Account::default(),
        secret: "tok".into(),
    };
    BitbucketClient::new(&fake.base, "acme", "app", Some(&cred))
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
fn create_marks_drafts() {
    let fake = Fake::start(vec![Route::new(
        "POST",
        "/pullrequests",
        vec![Resp::json(201, PR)],
    )]);
    client(&fake)
        .create(&NewReview {
            title: "Add login".into(),
            head: "feat/login".into(),
            base: Some("main".into()),
            draft: true,
            ..NewReview::default()
        })
        .unwrap();
    assert_eq!(json_of(&fake.seen()[0])["draft"], true);
    let fake = Fake::start(vec![Route::new(
        "POST",
        "/pullrequests",
        vec![Resp::json(201, PR)],
    )]);
    client(&fake)
        .create(&NewReview {
            title: "t".into(),
            head: "h".into(),
            base: Some("main".into()),
            ..NewReview::default()
        })
        .unwrap();
    assert!(json_of(&fake.seen()[0]).get("draft").is_none());
}

#[test]
fn decline_and_draft_use_the_pull_request_endpoints_and_reopen_is_refused() {
    let fake = Fake::start(vec![
        Route::new("POST", "/pullrequests/7/decline", vec![Resp::json(200, PR)]),
        Route::new("PUT", "/pullrequests/7", vec![Resp::json(200, PR)]),
        Route::new("GET", "/pullrequests/7", vec![Resp::json(200, PR)]),
    ]);
    let c = client(&fake);
    c.set_open(7, false).unwrap();
    assert!(c.set_open(7, true).unwrap_err().contains("no API"));
    c.set_draft(7, true).unwrap();
    let seen = fake.seen();
    let put = json_of(sent(&seen, "PUT", "/pullrequests/7"));
    assert_eq!(
        (put["draft"].as_bool(), put["title"].as_str()),
        (Some(true), Some("Add login"))
    );
    let caps = c.capabilities();
    assert!(caps.close && caps.draft && !caps.reopen && !caps.update_branch && !caps.rerun_checks);
    assert!(c.update_branch(7).is_err());
}

#[test]
fn inline_comments_form_threads_with_replies_and_resolve_state() {
    let comments = r#"{"values":[
      {"id":1,"content":{"raw":"why?"},"user":{"display_name":"Bob"},"created_on":"t1",
       "inline":{"path":"src/a.rs","to":12},"resolution":null},
      {"id":2,"content":{"raw":"because"},"user":{"display_name":"Ada"},"created_on":"t2",
       "inline":{"path":"src/a.rs","to":12},"parent":{"id":1}},
      {"id":3,"content":{"raw":"nested"},"user":{"display_name":"Bob"},"created_on":"t3",
       "inline":{"path":"src/a.rs","to":12},"parent":{"id":2}},
      {"id":4,"content":{"raw":"whole file"},"user":{"display_name":"Bob"},"created_on":"t4",
       "inline":{"path":"src/b.rs","to":null},"resolution":{"type":"comment_resolution"}},
      {"id":5,"content":{"raw":"general"},"user":{"display_name":"Bob"},"created_on":"t5"},
      {"id":6,"deleted":true,"content":{"raw":"gone"},"inline":{"path":"x","to":1}}]}"#;
    let fake = Fake::start(vec![
        Route::new(
            "GET",
            "/pullrequests/7/comments",
            vec![Resp::json(200, comments)],
        ),
        Route::new("POST", "/comments/1/resolve", vec![Resp::json(200, "{}")]),
        Route::new("DELETE", "/comments/1/resolve", vec![Resp::json(204, "")]),
        Route::new(
            "POST",
            "/pullrequests/7/comments",
            vec![Resp::json(201, "{}")],
        ),
        Route::new("GET", "/pullrequests/7", vec![Resp::json(200, PR)]),
    ]);
    let c = client(&fake);
    let threads = c.pr_threads(7).unwrap();
    assert_eq!(threads.head_oid, "abc123");
    assert_eq!(threads.threads.len(), 2);
    let first = &threads.threads[0];
    assert_eq!(
        (first.id.as_str(), first.line, first.comments.len()),
        ("1", Some(12), 3)
    );
    assert!(!first.resolved);
    let file = &threads.threads[1];
    assert!(file.resolved && file.line.is_none() && file.path == "src/b.rs");

    c.resolve_thread(7, "1", true).unwrap();
    c.resolve_thread(7, "1", false).unwrap();
    c.thread_reply(7, "1", "ok").unwrap();
    c.file_comment(7, "abc123", "src/b.rs", "file note")
        .unwrap();
    let seen = fake.seen();
    let posts: Vec<Value> = seen
        .iter()
        .filter(|s| s.method == "POST" && s.target.ends_with("/pullrequests/7/comments"))
        .map(json_of)
        .collect();
    assert_eq!(posts[0]["parent"]["id"], 1);
    assert_eq!(posts[1]["inline"]["path"], "src/b.rs");
    assert!(posts[1].get("parent").is_none());
}

#[test]
fn edit_changes_title_and_description_and_refuses_people() {
    let fake = Fake::start(vec![
        Route::new("PUT", "/pullrequests/7", vec![Resp::json(200, PR)]),
        Route::new("GET", "/pullrequests/7", vec![Resp::json(200, PR)]),
    ]);
    let c = client(&fake);
    c.edit(
        7,
        &PrEdit {
            body: Some("New body".into()),
            ..PrEdit::default()
        },
    )
    .unwrap();
    let put = json_of(sent(&fake.seen(), "PUT", "/pullrequests/7"));
    assert_eq!(
        (put["title"].as_str(), put["description"].as_str()),
        (Some("Add login"), Some("New body"))
    );
    let refused = c.edit(
        7,
        &PrEdit {
            add_reviewers: vec!["bob".into()],
            ..PrEdit::default()
        },
    );
    assert!(refused.is_err());
}

#[test]
fn files_and_check_log_read_diffstat_diff_and_the_failed_pipeline_step() {
    let diff =
        "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-x\n+y\n";
    let fake = Fake::start(vec![
        Route::new(
            "GET",
            "/pullrequests/7/diffstat",
            vec![Resp::json(
                200,
                r#"{"values":[{"status":"modified","lines_added":1,"lines_removed":1,"old":{"path":"src/a.rs"},"new":{"path":"src/a.rs"}}]}"#,
            )],
        ),
        Route::new("GET", "/pullrequests/7/diff", vec![Resp::json(200, diff)]),
        Route::new(
            "GET",
            "/pipelines/?",
            vec![Resp::json(
                200,
                r#"{"values":[{"build_number":12,"uuid":"{p-1}"}]}"#,
            )],
        ),
        Route::new(
            "GET",
            "/steps/?",
            vec![Resp::json(
                200,
                r#"{"values":[{"uuid":"{s-1}","state":{"result":{"name":"SUCCESSFUL"}}},{"uuid":"{s-2}","state":{"result":{"name":"FAILED"}}}]}"#,
            )],
        ),
        Route::new(
            "GET",
            "/steps/%7Bs-2%7D/log",
            vec![Resp::json(200, "build\nerror: boom\n")],
        ),
    ]);
    let c = client(&fake);
    let files = c.pr_files(7).unwrap();
    assert_eq!(files.len(), 1);
    assert!(files[0].patch.starts_with("@@ -1 +1 @@"));
    let log = c
        .check_log("https://bitbucket.org/acme/app/pipelines/results/12")
        .unwrap();
    assert_eq!(log, "build\nerror: boom");
    assert!(c.check_log("https://ci.test/other").is_err());
}
