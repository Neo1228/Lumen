//! Managed per-account sign-ins for agent CLIs: the account folder, the login run, choosing the
//! account, the environment of later launches and removal.

use std::fs;
use std::path::{Path, PathBuf};

use super::support::*;
use crate::*;

fn fake_cli(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    lumen_common::testutil::write_script(&path, body);
    path
}

/// Logs the folder variable and the arguments; a `login` run also writes the sign-in marker.
const CLAUDE_FAKE: &str = "#!/bin/sh\nprintf '%s|%s\\n' \"${CLAUDE_CONFIG_DIR-unset}\" \"$*\" > \"$OUT_FILE\"\nif [ \"$2\" = login ]; then printf '{\"oauthAccount\":{\"emailAddress\":\"dev@mail.test\"}}' > \"$CLAUDE_CONFIG_DIR/.claude.json\"; fi\n";
const CODEX_FAKE: &str = "#!/bin/sh\nprintf '%s|%s\\n' \"${CODEX_HOME-unset}\" \"$*\" > \"$OUT_FILE\"\nif [ \"$1\" = login ]; then printf '{\"tokens\":{}}' > \"$CODEX_HOME/auth.json\"; fi\n";

fn installed(path: &Path) -> AgentCliStatus {
    AgentCliStatus::Installed {
        path: path.to_string_lossy().into_owned(),
        version: Some("1.0.0".to_owned()),
    }
}

fn setup(tag: &str, id: &str, fake: &str) -> (State, TestDir, PathBuf) {
    let (mut state, dir) = fresh_state(tag);
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let script = fake_cli(&bin, "fake-cli", fake);
    let out = dir.join("out.log");
    state.set_agent_cli_status_for_test(id, installed(&script));
    assert!(state.set_agent_env(id, &format!("OUT_FILE={}", out.display())));
    (state, dir, out)
}

fn read_out(state: &mut State, out: &Path) -> String {
    wait_for(state, |_| {
        fs::read_to_string(out).is_ok_and(|text| text.ends_with('\n'))
    });
    let text = fs::read_to_string(out).expect("log");
    wait_for(state, |s| s.terminal_exit_info().is_some());
    text
}

#[test]
fn claude_account_signs_in_isolated_becomes_active_and_applies_to_launches() {
    let (mut state, dir, out) = setup("cli-acct-claude", "claude", CLAUDE_FAKE);
    let data = dir.join("data");
    let home = data.join("cli-accounts").join("claude").join("claude-1");
    assert!(state.cli_accounts_default_active(CliKind::Claude));
    assert!(state.cli_account_add(CliKind::Claude));
    assert!(home.is_dir(), "account folder created");
    let log = read_out(&mut state, &out);
    assert_eq!(
        log.trim_end(),
        format!("{}|auth login", home.display()),
        "login runs with the account folder"
    );
    // The login marker shows up: the account turns signed in and active by itself.
    wait_for(&mut state, |s| {
        s.cli_accounts_view(CliKind::Claude)
            .first()
            .is_some_and(|row| row.signed_in && row.active)
    });
    let rows = state.cli_accounts_view(CliKind::Claude);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].email, "dev@mail.test");
    assert!(!state.cli_accounts_default_active(CliKind::Claude));
    // A normal launch now carries the folder variable.
    let _ = fs::remove_file(&out);
    assert!(state.launch_agent_cli("claude"));
    let log = read_out(&mut state, &out);
    assert_eq!(log.trim_end(), format!("{}|", home.display()));
    // Back to the system default: no variable.
    state.cli_account_select(CliKind::Claude, None);
    let _ = fs::remove_file(&out);
    assert!(state.launch_agent_cli("claude"));
    let log = read_out(&mut state, &out);
    assert_eq!(log.trim_end(), "unset|");
    // The choice survives a restart.
    state.cli_account_select(CliKind::Claude, Some("claude-1"));
    drop(state);
    let reloaded = State::new_with_data_dir(data.clone());
    let rows = reloaded.cli_accounts_view(CliKind::Claude);
    assert!(rows.len() == 1 && rows[0].active && rows[0].signed_in);
    drop(reloaded);
    // Removing deletes the folder and returns to the default.
    let mut state = State::new_with_data_dir(data);
    state.cli_account_remove(CliKind::Claude, "claude-1");
    state.cli_account_remove(CliKind::Claude, "claude-1");
    assert!(!home.exists());
    assert!(state.cli_accounts_view(CliKind::Claude).is_empty());
    assert!(state.cli_accounts_default_active(CliKind::Claude));
}

#[test]
fn codex_account_uses_codex_home_and_other_ids_cannot_escape_the_root() {
    let (mut state, dir, out) = setup("cli-acct-codex", "codex", CODEX_FAKE);
    let home = dir
        .join("data")
        .join("cli-accounts")
        .join("codex")
        .join("codex-1");
    assert!(state.cli_account_add(CliKind::Codex));
    let log = read_out(&mut state, &out);
    assert_eq!(log.trim_end(), format!("{}|login", home.display()));
    wait_for(&mut state, |s| {
        s.cli_accounts_view(CliKind::Codex)
            .first()
            .is_some_and(|row| row.signed_in && row.active)
    });
    // A path-like id is refused and nothing outside the root is touched.
    let outside = dir.join("data").join("keep.txt");
    fs::write(&outside, "x").expect("outside file");
    state.cli_account_remove(CliKind::Codex, "../../keep.txt");
    state.cli_account_remove(CliKind::Codex, "../../keep.txt");
    state.cli_account_remove(CliKind::Codex, "..");
    state.cli_account_remove(CliKind::Codex, "..");
    assert!(outside.is_file());
    assert!(!state.cli_account_sign_in(CliKind::Codex, "../x"));
    assert_eq!(state.cli_accounts_view(CliKind::Codex).len(), 1);
    // Claude accounts stay separate from Codex ones.
    assert!(state.cli_accounts_view(CliKind::Claude).is_empty());
}

#[test]
fn a_missing_cli_creates_no_account() {
    let (mut state, dir) = fresh_state("cli-acct-missing");
    state.set_agent_cli_status_for_test("claude", AgentCliStatus::Missing);
    assert!(!state.cli_account_add(CliKind::Claude));
    assert!(state.cli_accounts_view(CliKind::Claude).is_empty());
    assert!(
        !dir.join("data")
            .join("cli-accounts")
            .join("claude")
            .exists()
    );
}

#[test]
fn a_damaged_account_list_is_reported_and_never_written_over() {
    let (mut state, dir) = fresh_state("cli-acct-damaged");
    let data = dir.join("data");
    let index = data.join("cli_accounts.json");
    let login = data.join("cli-accounts/claude/claude-1/.credentials.json");
    fs::create_dir_all(login.parent().expect("parent")).expect("home");
    fs::write(&login, "kept").expect("login");
    fs::write(&index, "{ torn").expect("index");
    assert!(state.cli_account_create(CliKind::Claude).is_none());
    assert!(!state.cli_account_add(CliKind::Claude));
    state.cli_account_select(CliKind::Claude, None);
    assert_eq!(fs::read_to_string(&index).expect("index"), "{ torn");
    assert_eq!(fs::read_to_string(&login).expect("login"), "kept");
    assert!(
        state.status().contains("cli_accounts.json"),
        "{}",
        state.status()
    );
}
