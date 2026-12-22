use super::*;
use crate::accounts::{Account, Credential};
use crate::forge::{HostedReview, NewReview};
use crate::testserver::{Fake, Resp, Route, Seen};

const PR: &str = r#"{"number":7,"title":"WIP: Add login","state":"open","merged":false,
  "html_url":"https://git.test/acme/app/pulls/7","mergeable":true,
  "head":{"ref":"feat","sha":"abc","repo":{"owner":{"login":"acme"}}},"base":{"ref":"main"},
  "user":{"login":"ada"},"assignees":[{"login":"ada"}],"labels":[{"name":"bug"}]}"#;

fn client(fake: &Fake) -> GiteaClient {
    let cred = Credential {
        account: Account::default(),
        secret: "gt".into(),
    };
    GiteaClient::new(&fake.base, "acme", "app", Some(&cred))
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
fn create_sends_wip_title_for_drafts_and_reviewers() {
    let fake = Fake::start(vec![Route::new(
        "POST",
        "/pulls",
        vec![Resp::json(201, PR)],
    )]);
    client(&fake)
        .create(&NewReview {
            title: "Add login".into(),
            head: "feat".into(),
            base: Some("main".into()),
            draft: true,
            reviewers: vec!["bob".into()],
            ..NewReview::default()
        })
        .unwrap();
    let body = json_of(&fake.seen()[0]);
    assert_eq!(body["title"], "WIP: Add login");
    assert_eq!(body["reviewers"], json!(["bob"]));
}

#[test]
fn lifecycle_calls_use_the_documented_endpoints() {
    let fake = Fake::start(vec![
        Route::new("PATCH", "/pulls/7", vec![Resp::json(201, PR)]),
        Route::new("POST", "/pulls/7/update", vec![Resp::json(200, "{}")]),
        Route::new("GET", "/pulls/7", vec![Resp::json(200, PR)]),
    ]);
    let c = client(&fake);
    c.set_open(7, false).unwrap();
    c.set_draft(7, false).unwrap();
    c.update_branch(7).unwrap();
    let seen = fake.seen();
    let patches: Vec<Value> = seen
        .iter()
        .filter(|s| s.method == "PATCH")
        .map(json_of)
        .collect();
    assert_eq!(patches[0]["state"], "closed");
    assert_eq!(
        patches[1]["title"], "Add login",
        "the WIP prefix is dropped"
    );
    assert!(
        sent(&seen, "POST", "/pulls/7/update?style=merge")
            .body
            .is_empty()
    );
    assert!(c.capabilities().reopen && !c.capabilities().file_comment);
}

#[test]
fn review_comments_group_into_threads_that_resolve_and_take_replies() {
    let comments = r#"[
      {"id":101,"path":"src/a.rs","position":12,"body":"why?","user":{"login":"bob"},
       "created_at":"t1","html_url":"u1","resolver":null},
      {"id":102,"path":"src/a.rs","position":12,"body":"because","user":{"login":"ada"},
       "created_at":"t2","html_url":"u2","resolver":null},
      {"id":103,"path":"src/b.rs","position":0,"original_position":4,"body":"old",
       "user":{"login":"bob"},"created_at":"t3","html_url":"u3","resolver":{"login":"ada"}}]"#;
    let fake = Fake::start(vec![
        Route::new(
            "GET",
            "/reviews/9/comments",
            vec![Resp::json(200, comments)],
        ),
        Route::new(
            "GET",
            "/pulls/7/reviews?",
            vec![Resp::json(200, r#"[{"id":9,"comments_count":3}]"#)],
        ),
        Route::new(
            "POST",
            "/pulls/comments/101/resolve",
            vec![Resp::json(200, "{}")],
        ),
        Route::new(
            "POST",
            "/pulls/comments/101/unresolve",
            vec![Resp::json(200, "{}")],
        ),
        Route::new("POST", "/pulls/7/reviews", vec![Resp::json(200, "{}")]),
        Route::new("GET", "/pulls/7", vec![Resp::json(200, PR)]),
    ]);
    let c = client(&fake);
    let threads = c.pr_threads(7).unwrap();
    assert_eq!(threads.head_oid, "abc");
    assert_eq!(threads.threads.len(), 2);
    let first = &threads.threads[0];
    assert_eq!((first.path.as_str(), first.line), ("src/a.rs", Some(12)));
    assert_eq!(first.comments.len(), 2);
    assert!(!first.resolved && first.can_resolve);
    assert!(threads.threads[1].resolved && threads.threads[1].outdated);

    c.resolve_thread(7, &first.id, true).unwrap();
    c.resolve_thread(7, &first.id, false).unwrap();
    c.thread_reply(7, &first.id, "ok").unwrap();
    let seen = fake.seen();
    assert!(sent(&seen, "POST", "/comments/101/resolve").body.is_empty());
    assert!(
        sent(&seen, "POST", "/comments/101/unresolve")
            .body
            .is_empty()
    );
    let reply = seen
        .iter()
        .rfind(|s| s.method == "POST" && s.target.ends_with("/pulls/7/reviews"))
        .unwrap();
    let body = json_of(reply);
    assert_eq!(body["comments"][0]["path"], "src/a.rs");
    assert_eq!(body["comments"][0]["new_position"], 12);
    assert!(c.thread_reply(7, "bad-id", "x").is_err());
}

#[test]
fn edit_merges_assignees_and_labels_and_requests_reviewers() {
    let fake = Fake::start(vec![
        Route::new("PATCH", "/pulls/7", vec![Resp::json(201, PR)]),
        Route::new("PUT", "/issues/7/labels", vec![Resp::json(200, "[]")]),
        Route::new("POST", "/requested_reviewers", vec![Resp::json(201, "[]")]),
        Route::new("GET", "/pulls/7", vec![Resp::json(200, PR)]),
    ]);
    client(&fake)
        .edit(
            7,
            &PrEdit {
                title: Some("New".into()),
                add_assignees: vec!["bob".into()],
                add_labels: vec!["ui".into()],
                add_reviewers: vec!["eve".into()],
                ..PrEdit::default()
            },
        )
        .unwrap();
    let seen = fake.seen();
    let patch = json_of(sent(&seen, "PATCH", "/pulls/7"));
    assert_eq!(patch["title"], "New");
    assert_eq!(patch["assignees"], json!(["ada", "bob"]));
    assert_eq!(
        json_of(sent(&seen, "PUT", "/labels"))["labels"],
        json!(["bug", "ui"])
    );
    assert!(
        sent(&seen, "POST", "/requested_reviewers")
            .body
            .contains("eve")
    );
}

#[test]
fn check_log_maps_the_web_run_and_job_index_to_api_ids() {
    let fake = Fake::start(vec![
        Route::new(
            "GET",
            "/actions/runs?limit",
            vec![Resp::json(
                200,
                r#"{"workflow_runs":[{"id":55,"run_number":3}]}"#,
            )],
        ),
        Route::new(
            "GET",
            "/actions/runs/55/jobs",
            vec![Resp::json(200, r#"{"jobs":[{"id":800},{"id":900}]}"#)],
        ),
        Route::new(
            "GET",
            "/actions/jobs/900/logs",
            vec![Resp::json(200, "a\nb\nboom\n")],
        ),
    ]);
    let c = client(&fake);
    let log = c
        .check_log("https://git.test/acme/app/actions/runs/3/jobs/1")
        .unwrap();
    assert_eq!(log, "a\nb\nboom");
    assert!(c.check_log("https://git.test/other").is_err());
}
