//! The command table promises that every verb does its work or fails: no handler may answer
//! success on its own.

use lumen_common::testutil::TestDir;

use super::run_with_data_dir;
use super::spec::SURFACE_COMMANDS;

/// Verbs that only read and so may succeed on an empty data folder.
const READS: &[&str] = &[
    "account list",
    "agent hooks status",
    "agent installed",
    "agent models",
    "artifacts list",
    "automations list",
    "automations runs",
    "bot list",
    "computer capabilities",
    // Writes the stop sentinel and nothing else.
    "computer stop",
    "diagnostics memory",
    "file open-changed",
    "host list",
    "mcp list",
    "pair devices",
    "plugin catalog list",
    "ports",
    "project setups",
    "repo list",
    "search",
    "skills installed",
    "skills list",
    "terminal-daemon status",
    "terminal-daemon restart",
    "worktree current",
    "worktree ps",
];

/// Verbs a test must not run: they reach this machine's clipboard, home folder, agent CLIs,
/// devices or a tracker account, or block.
const UNSAFE_HERE: &[&str] = &[
    "account add",
    "agent hooks on",
    "agent hooks off",
    "clipboard read",
    "clipboard write",
    "plugin create",
    "terminal-daemon run",
];
const UNSAFE_GROUPS: &[&str] = &["emulator", "linear", "jira"];

#[test]
fn a_verb_with_nothing_to_act_on_fails_instead_of_reporting_success() {
    let data = TestDir::with_prefix("lumen-cli", "no-fake-success");
    let mut fake = Vec::new();
    for command in SURFACE_COMMANDS {
        let name = command.path.join(" ");
        if READS.contains(&name.as_str())
            || UNSAFE_HERE.contains(&name.as_str())
            || UNSAFE_GROUPS.contains(&command.path[0])
        {
            continue;
        }
        let mut args: Vec<String> = command.path.iter().map(|w| (*w).to_owned()).collect();
        for flag in command.flags {
            args.push(flag.long.to_owned());
            if flag.value.is_some() {
                args.push("999999".to_owned());
            }
        }
        if !command.positional.is_empty() {
            args.push("999999".to_owned());
        }
        if run_with_data_dir(&args, Some(&data)) == Ok(0) {
            fake.push(args.join(" "));
        }
    }
    assert!(
        fake.is_empty(),
        "reported success without doing anything: {fake:#?}"
    );
}

#[test]
fn removed_stubs_are_unknown_commands() {
    let data = TestDir::with_prefix("lumen-cli", "removed-stubs");
    for line in [
        "auth login",
        "vm env doctor",
        "environment add",
        "automations watch-pr",
        "automations cancel-run",
        "tab annotations",
        "mouse click",
        "gmail search",
        "serve service status",
    ] {
        let args: Vec<String> = line.split(' ').map(str::to_owned).collect();
        assert_ne!(run_with_data_dir(&args, Some(&data)), Ok(0), "{line}");
    }
}

fn run(data: &TestDir, line: &[&str]) -> Result<i32, crate::error::CliError> {
    let args: Vec<String> = line.iter().map(|w| (*w).to_owned()).collect();
    run_with_data_dir(&args, Some(data))
}

#[test]
fn pair_revoke_removes_the_stored_device_and_only_a_known_one() {
    let data = TestDir::with_prefix("lumen-cli", "pair-revoke");
    std::fs::write(
        data.join("companion.json"),
        format!(
            r#"{{"devices":[{{"id":"dev-1","name":"Phone","token_hash":"{}","created_unix":1,"last_seen_unix":1}}]}}"#,
            "00".repeat(32)
        ),
    )
    .expect("seed device");
    assert!(run(&data, &["pair", "revoke", "dev-123"]).is_err());
    assert_eq!(lumen_companion::pwa::list_paired_devices(&data).len(), 1);
    assert_eq!(run(&data, &["pair", "revoke", "dev-1"]), Ok(0));
    assert!(lumen_companion::pwa::list_paired_devices(&data).is_empty());
    let err = run(&data, &["pair", "new"]).unwrap_err();
    assert!(err.contains("no companion server is running"), "{err}");
}

#[test]
fn account_select_and_rm_change_the_managed_store() {
    let data = TestDir::with_prefix("lumen-cli", "accounts");
    std::fs::write(
        data.join("cli_accounts.json"),
        r#"{"accounts":[{"id":"claude-1","cli":"claude","name":"Claude 1"}]}"#,
    )
    .expect("seed account");
    let stored = || std::fs::read_to_string(data.join("cli_accounts.json")).expect("index");
    assert!(
        run(
            &data,
            &["account", "rm", "--agent", "claude", "--account", "x"]
        )
        .is_err()
    );
    assert_eq!(
        run(
            &data,
            &[
                "account",
                "select",
                "--agent",
                "claude",
                "--account",
                "claude-1"
            ]
        ),
        Ok(0)
    );
    assert!(
        stored().contains("\"claude\": \"claude-1\""),
        "{}",
        stored()
    );
    assert_eq!(
        run(
            &data,
            &[
                "account",
                "rm",
                "--agent",
                "claude",
                "--account",
                "claude-1"
            ]
        ),
        Ok(0)
    );
    assert!(!stored().contains("claude-1"), "{}", stored());
}

#[test]
fn computer_stop_engages_the_kill_switch() {
    let data = TestDir::with_prefix("lumen-cli", "computer-stop");
    let kill = lumen_common::kill_switch::kill_switch_path(&data);
    assert!(!kill.exists());
    let args = ["computer".to_owned(), "stop".to_owned()];
    assert_eq!(run_with_data_dir(&args, Some(&data)).unwrap(), 0);
    assert!(kill.exists());
}
