//! The pull request page's review half against a fake `gh`: reviewers and merge state, review
//! threads with reactions, changed files with persisted viewed marks, thread actions, file
//! comments and auto-merge. The scenario runs in a child process whose `PATH` starts with the shim.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::model::{PrDraftTarget, PrLoad, PrTab};
use crate::State;

fn settle(state: &mut State) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        state.tick();
        if !state.has_running_tasks() {
            return;
        }
        assert!(Instant::now() < deadline, "timed out settling forge tasks");
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[cfg(unix)]
const SHIM: &str = r##"#!/bin/sh
echo "$*" >> "$LUMEN_SHIM_LOG"
if [ "$1" = "--version" ]; then echo "gh 2.0"; exit 0; fi
if [ "$1" = "pr" ] && [ "$2" = "view" ]; then
  echo '{"number":7,"title":"Add retry","state":"OPEN","url":"https://github.com/acme/lumen/pull/7","headRefName":"retry","baseRefName":"main","mergeable":"MERGEABLE","statusCheckRollup":[{"conclusion":"SUCCESS"},{"state":"PENDING"}],"body":"Body","author":{"login":"mira"},"comments":[{"author":{"login":"jun"},"body":"Nice","createdAt":"2026-12-19T10:00:00Z","url":"https://x/c1"}],"isDraft":false,"mergeStateStatus":"BLOCKED","reviewDecision":"REVIEW_REQUIRED","autoMergeRequest":null,"reviewRequests":[{"login":"ana"}],"latestReviews":[{"author":{"login":"bo"},"state":"APPROVED"}],"headRefOid":"abc123"}'
  exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "checks" ]; then echo '[]'; exit 0; fi
if [ "$1" = "pr" ] && [ "$2" = "diff" ]; then
  printf 'diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\ndiff --git a/b.md b/b.md\nnew file mode 100644\n--- /dev/null\n+++ b/b.md\n@@ -0,0 +1 @@\n+hello\n'
  exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "merge" ]; then echo "merge ok"; exit 0; fi
if [ "$1" = "api" ] && [ "$2" = "graphql" ]; then
  case "$*" in
    *reviewThreads*) echo '{"data":{"repository":{"pullRequest":{"headRefOid":"abc123","comments":{"nodes":[{"url":"https://x/c1","reactionGroups":[{"content":"HEART","reactors":{"totalCount":3}}]}]},"reviewThreads":{"nodes":[{"id":"T1","isResolved":false,"isOutdated":false,"viewerCanResolve":true,"path":"src/a.rs","line":2,"originalLine":2,"comments":{"nodes":[{"id":"C1","url":"u1","body":"Why new?","createdAt":"2026-12-19T10:00:00Z","author":{"login":"ana"},"reactionGroups":[]}]}},{"id":"T2","isResolved":true,"isOutdated":false,"viewerCanResolve":true,"path":"b.md","line":1,"originalLine":1,"comments":{"nodes":[]}}]}}}}}';;
    *) echo '{"data":{}}';;
  esac
  exit 0
fi
if [ "$1" = "api" ]; then
  case "$2" in
    *pulls/7/files*) printf '%s\n' '{"path":"src/a.rs","old":"","status":"modified","additions":1,"deletions":1}' '{"path":"b.md","old":"","status":"added","additions":1,"deletions":0}';;
    *pulls/7/comments*) echo '{}';;
    *) echo '{}';;
  esac
  exit 0
fi
echo "unexpected gh args: $*" >&2
exit 1
"##;

#[cfg(unix)]
fn git_ok(dir: &std::path::Path, args: &[&str]) -> bool {
    let mut command = std::process::Command::new("git");
    crate::common::clear_git_env(&mut command);
    command
        .args(args)
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(unix)]
fn scenario(root: &std::path::Path) {
    let repo = root.join("repo");
    let log = root.join("gh.log");
    let mut state = State::new_with_data_dir(root.join("data"));
    state.set_workspace(&repo);
    state.open_forge_pr("7");
    settle(&mut state);
    let pr = state.forge_pr();
    let detail = pr.detail.clone().expect("detail");
    assert_eq!(detail.merge_state, "BLOCKED");
    assert_eq!(detail.review_decision, "REVIEW_REQUIRED");
    assert_eq!(detail.head_oid, "abc123");
    assert_eq!(detail.reviewers.len(), 2);
    assert_eq!(detail.reviewers[0].name, "ana");
    assert_eq!(detail.reviewers[0].state, "REQUESTED");
    assert_eq!(detail.reviewers[1].state, "APPROVED");
    assert_eq!(pr.threads_load, PrLoad::Ready);
    assert_eq!(pr.threads.len(), 2);
    assert_eq!(detail.comments[0].reactions[0].count, 3);
    // Review required, checks running: the merge button is off, auto-merge can be armed.
    let decision = crate::forge_pages::merge_decision(&detail);
    assert_eq!(decision.status, "review_required");
    assert_eq!(decision.auto, crate::forge_pages::AutoMerge::Available);
    // Resolved threads start collapsed, open ones open.
    assert!(state.pr_thread_open("T1"));
    assert!(!state.pr_thread_open("T2"));

    state.set_forge_pr_tab(PrTab::Files);
    settle(&mut state);
    let files = &state.forge_pr().files;
    assert_eq!(files.load, PrLoad::Ready, "{:?}", files.load);
    assert_eq!(files.files.len(), 2);
    assert_eq!(files.totals(), (2, 1));
    let first = files.files[0].diff.as_ref().expect("first file expanded");
    assert!(first.0.content_h() > 0.0);
    assert_eq!(first.0.lines.len(), 3);
    state.pr_toggle_viewed(0);
    settle(&mut state);
    assert_eq!(state.pr_viewed_count(), 1);
    assert!(
        !state.forge_pr().files.files[0].expanded,
        "viewed collapses"
    );
    let saved = fs::read_to_string(root.join("data").join("pr-viewed.json")).unwrap_or_default();
    assert!(saved.contains("src/a.rs"), "{saved}");

    state.pr_resolve_thread("T1");
    settle(&mut state);
    assert!(state.forge_pr().threads[0].resolved);
    state.pr_open_draft(PrDraftTarget::Thread("T1".into()));
    state.forge.pr.draft.as_mut().expect("draft").text = "Because.".into();
    state.pr_submit_draft();
    settle(&mut state);
    assert!(state.forge_pr().draft.is_none());
    state.pr_open_draft(PrDraftTarget::File("b.md".into()));
    state.forge.pr.draft.as_mut().expect("draft").text = "Add a title".into();
    state.pr_submit_draft();
    settle(&mut state);
    assert!(
        state.forge_pr().action_error.is_none(),
        "{:?}",
        state.forge_pr().action_error
    );
    state.pr_toggle_auto_merge();
    settle(&mut state);

    let calls = fs::read_to_string(&log).unwrap_or_default();
    for needle in [
        "resolveReviewThread",
        "addPullRequestReviewThreadReply",
        "subject_type=file",
        "commit_id=abc123",
        "path=b.md",
        "pr merge 7 --auto --merge",
    ] {
        assert!(calls.contains(needle), "missing {needle} in:\n{calls}");
    }

    // A new session reads the viewed mark back.
    let mut again = State::new_with_data_dir(root.join("data"));
    again.set_workspace(&repo);
    again.open_forge_pr("7");
    settle(&mut again);
    again.set_forge_pr_tab(PrTab::Files);
    settle(&mut again);
    assert_eq!(again.pr_viewed_count(), 1);
    assert!(!again.forge_pr().files.files[0].expanded);
}

#[cfg(unix)]
#[test]
fn review_pages_run_against_a_fake_gh() {
    use std::os::unix::fs::PermissionsExt;
    if let Some(dir) = std::env::var_os("LUMEN_STATE_GH_REVIEW_DIR") {
        scenario(&PathBuf::from(dir));
        return;
    }
    let root = std::env::temp_dir().join(format!("lumen-state-gh-review-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let bin = root.join("bin");
    let repo = root.join("repo");
    assert!(fs::create_dir_all(&bin).is_ok());
    assert!(fs::create_dir_all(&repo).is_ok());
    let gh = bin.join("gh");
    assert!(fs::write(&gh, SHIM).is_ok());
    let _ = fs::set_permissions(&gh, fs::Permissions::from_mode(0o755));
    assert!(git_ok(&repo, &["init", "-q"]));
    assert!(git_ok(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/lumen.git"
        ]
    ));
    let mut path = std::ffi::OsString::from(&bin);
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    let output = std::process::Command::new(std::env::current_exe().unwrap_or_default())
        .arg("--exact")
        .arg("forge_pages::review_tests::review_pages_run_against_a_fake_gh")
        .arg("--nocapture")
        .env("PATH", path)
        .env("LUMEN_STATE_GH_REVIEW_DIR", &root)
        .env("LUMEN_SHIM_LOG", root.join("gh.log"))
        .output();
    let _ = fs::remove_dir_all(&root);
    match output {
        Ok(output) => assert!(
            output.status.success(),
            "gh review child failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(err) => panic!("failed to spawn gh review test process: {err}"),
    }
}
