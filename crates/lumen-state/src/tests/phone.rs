//! What a paired phone can make the desktop do: replies and new tasks that leave the desktop
//! where it is, and notices that reach the phone once the person has walked away.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lumen_companion::cli_queue::{CliRequest, enqueue};
use lumen_provider::ChatEvent;

use super::support::*;
use crate::*;

type Folders = Arc<Mutex<Vec<PathBuf>>>;

/// A desktop in `dir/workspace` whose model records the folder of every turn.
fn desktop(tag: &str) -> (State, TestDir, Folders) {
    let (mut state, dir) = fresh_state(tag);
    let folders = Folders::default();
    let seen = Arc::clone(&folders);
    // Fake models are process-wide: one name per test.
    assert!(
        state.add_fake_model(tag, "fake-model", move |request, emit| {
            if let Ok(mut seen) = seen.lock() {
                seen.push(request.cwd.clone());
            }
            emit(ChatEvent::Done {
                text: "done".to_owned(),
            });
        })
    );
    state.models.provider = tag.to_owned();
    state.models.model = "fake-model".to_owned();
    (state, dir, folders)
}

fn canonical(path: &Path) -> PathBuf {
    lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Queue a phone request the way the companion server does, and let the desktop finish it.
fn from_phone(state: &mut State, request: &str, session: &str, workspace: &str, text: &str) {
    enqueue(
        &state.host.data_dir,
        CliRequest::RemotePrompt {
            request: request.to_owned(),
            text: text.to_owned(),
            session: session.to_owned(),
            workspace: workspace.to_owned(),
        },
    )
    .expect("queued");
    state.force_queue_poll();
    state.tick();
    wait_for(state, |state| !state.busy());
}

fn mirror(state: &mut State) -> serde_json::Value {
    state.flush_saves();
    std::fs::read(
        state
            .host
            .data_dir
            .join(lumen_core::paths::COMPANION_STATE_FILE),
    )
    .ok()
    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    .expect("phone mirror")
}

fn result_of(mirror: &serde_json::Value, request: &str) -> serde_json::Value {
    mirror["results"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|result| result["request"] == request)
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_phone_reply_runs_in_the_sessions_folder_and_leaves_the_desktop_alone() {
    let (mut state, dir, folders) = desktop("phone-reply");
    let first = canonical(&dir.join("workspace"));
    state.composer.draft = "one".into();
    state.submit();
    wait_for(&mut state, |state| !state.busy());
    let followed = state.active_session().expect("session").id.clone();

    // The person moves on to another project and session.
    let second = dir.join("other");
    std::fs::create_dir_all(&second).expect("dir");
    state.set_workspace(&second);
    state.new_session();
    let shown = state.active_session().expect("session").id.clone();
    state.composer.draft = "half a thought".into();

    from_phone(&mut state, "r1", &followed, "", "two");

    assert_eq!(*folders.lock().expect("folders"), [first.clone(), first]);
    assert_eq!(
        state.ws.cwd,
        canonical(&second),
        "the workspace did not switch"
    );
    assert_eq!(state.active_session().expect("session").id, shown);
    assert_eq!(state.composer.draft, "half a thought");
    let replied = state
        .chats
        .sessions
        .iter()
        .find(|session| session.id == followed)
        .expect("session");
    assert!(replied.messages.iter().any(|message| message.text == "two"));
    let mirror = mirror(&mut state);
    assert_eq!(result_of(&mirror, "r1")["status"], "sent");
    assert_eq!(result_of(&mirror, "r1")["session"], followed.as_str());
}

#[test]
fn a_phone_task_starts_a_session_in_the_chosen_folder_without_selecting_it() {
    let (mut state, dir, folders) = desktop("phone-task");
    let shown = state.active_session().expect("session").id.clone();
    let other = dir.join("other");
    std::fs::create_dir_all(&other).expect("dir");
    let before = state.ws.cwd.clone();

    from_phone(
        &mut state,
        "r1",
        "",
        &other.to_string_lossy(),
        "fix the build",
    );

    assert_eq!(*folders.lock().expect("folders"), [canonical(&other)]);
    assert_eq!(state.ws.cwd, before);
    assert_eq!(state.active_session().expect("session").id, shown);
    let mirror = mirror(&mut state);
    let started = result_of(&mirror, "r1")["session"].clone();
    assert!(started.as_str().is_some_and(|id| id != shown), "{mirror}");
    let listed = mirror["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|session| session["id"] == started)
        .cloned()
        .unwrap_or_default();
    assert_eq!(listed["title"], "fix the build");
    assert_eq!(
        listed["workspace"].as_str(),
        Some(canonical(&other).to_string_lossy().as_ref())
    );
}

#[test]
fn a_refused_phone_request_says_why_and_changes_nothing() {
    let (mut state, dir, folders) = desktop("phone-refused");
    let shown = state.active_session().expect("session").id.clone();
    let messages = state.active_session().expect("session").messages.len();

    from_phone(&mut state, "gone", "no-such-session", "", "hello");
    from_phone(
        &mut state,
        "nowhere",
        "",
        &dir.join("missing").to_string_lossy(),
        "hello",
    );

    assert!(folders.lock().expect("folders").is_empty());
    assert_eq!(state.active_session().expect("session").id, shown);
    assert_eq!(
        state.active_session().expect("session").messages.len(),
        messages
    );
    let mirror = mirror(&mut state);
    // The code lets the phone say why in its own language.
    for (request, code) in [("gone", "session_gone"), ("nowhere", "workspace")] {
        let result = result_of(&mirror, request);
        assert_eq!(result["status"], "refused", "{mirror}");
        assert_eq!(result["code"], code, "{mirror}");
        assert!(
            result["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
    }
}

#[test]
fn a_focused_but_unattended_window_still_tells_the_phone() {
    let (mut state, _dir, _folders) = desktop("phone-idle");
    let session = state.active_session().expect("session").id.clone();
    let cwd = state.ws.cwd.clone();
    state.attention.notifications = true;
    state.set_window_focused(true);
    state.store.clock.freeze();
    state.handle_scroll(0.0);

    state.complete_attention_in(&session, &cwd, "Turn complete", "done", "turn");
    state.tick();
    assert!(state.sent_phone_notices().is_empty(), "the person is here");

    state.store.clock.advance(Duration::from_secs(61));
    state.tick();
    assert_eq!(
        state.sent_phone_notices(),
        [("Turn complete".to_owned(), Some(session.clone()))]
    );

    // Seen on screen: input after the notice drops it.
    state.store.clock.advance(Duration::from_secs(1));
    state.handle_scroll(0.0);
    state.complete_attention_in(&session, &cwd, "Turn complete", "again", "turn");
    state.store.clock.advance(Duration::from_secs(1));
    state.handle_scroll(0.0);
    state.store.clock.advance(Duration::from_secs(61));
    state.tick();
    assert_eq!(state.sent_phone_notices().len(), 1);
}

#[test]
fn the_phone_mirror_lists_projects_and_their_worktrees() {
    let (mut state, _dir, _folders) = desktop("phone-projects");
    state.scene_workspaces();
    let projects = state.phone_projects();
    let (project, listed) = projects
        .iter()
        .filter_map(|project| Some((project, project["workspaces"].as_array()?)))
        .find(|(_, workspaces)| workspaces.len() > 1)
        .expect("a project with worktrees");
    let name = project["name"].as_str().expect("project name");
    let offered = state.phone_workspaces();
    for worktree in listed {
        let entry = offered
            .iter()
            .find(|entry| entry["path"] == worktree["path"])
            .expect("every worktree can take a task");
        let shown = entry["name"].as_str().unwrap_or_default();
        // A folder already offered as recent keeps its own name.
        assert!(
            shown.starts_with(name) || !shown.contains('\u{b7}'),
            "{shown}"
        );
    }
    state.save();
    let mirror = mirror(&mut state);
    assert_eq!(mirror["projects"], serde_json::Value::Array(projects));
}
