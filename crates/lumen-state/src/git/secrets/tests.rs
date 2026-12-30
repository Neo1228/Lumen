//! The gates against real repositories in temporary directories, through the panel and the slash
//! commands.

use lumen_common::testutil::{TestDir, git, init_repo, temp_dir};
use std::time::{Duration, Instant};

use super::{StopKind, Warnings};
use crate::State;

struct Fixture {
    state: State,
    repo: TestDir,
    _remote: TestDir,
    _data: TestDir,
}

fn key() -> String {
    ["glpat", "-Ab3Cd5Ef7Gh9Jk2Lm4Np6"].concat()
}

fn fixture() -> Fixture {
    let (repo, remote, data) = (
        temp_dir("gate-repo"),
        temp_dir("gate-remote"),
        temp_dir("gate-data"),
    );
    git(&remote, &["init", "-q", "--bare"]);
    init_repo(&repo);
    std::fs::write(repo.join("a.txt"), "one\n").expect("write");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "one"]);
    let url = remote.to_string_lossy().into_owned();
    git(&repo, &["remote", "add", "origin", &url]);
    git(&repo, &["push", "-qu", "origin", "main"]);
    let mut state = State::new_with_data_dir(data.to_path_buf());
    state.ws.cwd = repo.to_path_buf();
    state.ws.shell_timeout = Duration::from_secs(300);
    state.store.save_debounce = Duration::from_secs(60);
    Fixture {
        state,
        repo,
        _remote: remote,
        _data: data,
    }
}

impl Fixture {
    fn run(&mut self) {
        let end = Instant::now() + Duration::from_secs(240);
        loop {
            self.state.tick();
            if !self.state.scm.ops.running
                && self.state.host.tasks.is_empty()
                && self.state.scm.refresh.is_none()
            {
                return;
            }
            assert!(Instant::now() < end, "timed out");
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn commits(&self) -> String {
        git(&self.repo, &["log", "--format=%s"])
    }

    fn pushed(&self) -> String {
        git(&self.repo, &["log", "--format=%s", "origin/main"])
    }

    fn stopped(&self) -> Option<(StopKind, Vec<String>)> {
        self.state
            .secret_stop()
            .map(|stop| (stop.kind(), stop.lines()))
    }

    fn stage_key(&mut self) {
        std::fs::write(self.repo.join("k.txt"), format!("x\n{}\n", key())).expect("write");
        git(&self.repo, &["add", "."]);
    }
}

#[test]
fn a_planted_key_stops_the_panel_commit_and_then_the_push() {
    let mut f = fixture();
    f.stage_key();
    f.state
        .set_inspector_tab(crate::InspectorTab::SourceControl);
    f.state.scm_refresh_now();
    f.run();
    f.state.scm.message.set_text("two");
    f.state.scm_commit();
    f.run();
    assert_eq!(f.commits().trim(), "one");
    let (kind, lines) = f.stopped().expect("stopped");
    assert_eq!((kind, lines.len()), (StopKind::Commit, 1));
    assert_eq!(lines[0], "k.txt:2 (gitlab-token)");
    assert!(!f.state.status.text().contains(&key()));
    assert_eq!(f.state.scm.message.text(), "two", "the message stays");

    f.state.secret_stop_proceed();
    f.run();
    assert_eq!(f.commits().lines().next(), Some("two"));
    assert_eq!(f.stopped(), None);

    // Letting it into the commit does not let it out of the machine.
    f.state.scm_push(false);
    f.run();
    assert_eq!(f.stopped().map(|(kind, _)| kind), Some(StopKind::Push));
    assert_eq!(f.pushed().trim(), "one");
    f.state.secret_stop_cancel();
    assert_eq!(f.pushed().trim(), "one");
}

#[test]
fn slash_commit_and_push_are_gated() {
    let mut f = fixture();
    f.stage_key();
    f.state.handle_git_command("commit two");
    f.run();
    assert_eq!(f.commits().trim(), "one");
    assert_eq!(f.stopped().map(|(kind, _)| kind), Some(StopKind::Commit));
    f.state.secret_stop_proceed();
    f.run();
    assert_eq!(f.commits().lines().next(), Some("two"));

    f.state.handle_git_command("push");
    f.run();
    assert_eq!(f.stopped().map(|(kind, _)| kind), Some(StopKind::Push));
    assert_eq!(f.pushed().trim(), "one");
    f.state.secret_stop_proceed();
    f.run();
    assert_eq!(f.pushed().lines().next(), Some("two"));
}

#[test]
fn an_allow_comment_passes_and_a_guess_only_warns() {
    let mut f = fixture();
    let allowed = format!("{} # gitleaks:allow\npassword = \"Zq8vLmN2pRtY\"\n", key());
    std::fs::write(f.repo.join("k.txt"), allowed).expect("write");
    git(&f.repo, &["add", "."]);
    f.state.handle_git_command("commit two");
    f.run();
    assert_eq!(f.stopped(), None);
    assert_eq!(f.commits().lines().next(), Some("two"));

    let mut warnings = Warnings::default();
    super::git_gate(
        &f.repo,
        &["push".to_owned()],
        &super::Accepted::default(),
        &mut warnings,
    )
    .expect("only a warning");
    assert!(warnings.text().is_some_and(|w| w.contains("k.txt:2")));
}

#[test]
fn continuing_a_merge_or_a_rebase_passes_the_commit_gate() {
    let mut f = fixture();
    f.stage_key();
    for args in [
        &["-c", "core.editor=true", "commit", "--no-edit"][..],
        &["-c", "core.editor=true", "rebase", "--continue"][..],
    ] {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let stopped = super::git_gate(
            &f.repo,
            &args,
            &super::Accepted::default(),
            &mut Warnings::default(),
        );
        assert!(
            matches!(&stopped, Err(lumen_git::GitError::Secrets(b)) if !b.push),
            "{args:?} {stopped:?}"
        );
    }
}
