use super::load::{unix_problem, windows_problem};
use super::*;
use crate::testutil::TestDir;

fn policy(body: &str) -> AdminPolicy {
    let policy = AdminPolicy::parse(Path::new("/policy.json"), body);
    assert_eq!(policy.warning(), None, "{body}");
    policy
}

#[test]
fn modes_are_limited_and_clamped_downwards() {
    let policy = policy(r#"{"version":1,"permissionModes":["plan","build"]}"#);
    assert!(policy.check_mode("build").is_ok());
    for refused in ["accept-edits", "full", "FULL", ""] {
        assert!(policy.check_mode(refused).is_err(), "{refused:?}");
    }
    assert_eq!(policy.clamp_mode("full"), Some("build"));
    assert_eq!(policy.clamp_mode("plan"), Some("plan"));
    let only_full = self::policy(r#"{"version":1,"permissionModes":["full"]}"#);
    assert_eq!(only_full.clamp_mode("build"), Some("full"));
    let none = self::policy(r#"{"version":1,"permissionModes":[]}"#);
    assert_eq!(none.clamp_mode("build"), None);
}

#[test]
fn denied_commands_survive_disguises() {
    let policy = policy(r#"{"version":1,"deniedCommands":["curl","git push"]}"#);
    let refused = [
        "curl https://x.invalid",
        "CURL https://x.invalid",
        "/usr/bin/curl x",
        r"C:\Windows\System32\curl.exe x",
        r"c\url x",
        r#"c"u"rl x"#,
        "c^url x",
        "c`url x",
        "cu\\\nrl x",
        "ls && curl x",
        "ls; curl x",
        "ls | curl -d @- x",
        "echo $(curl x)",
        "echo `curl x`",
        "(curl x)",
        "env A=1 curl x",
        "nohup nice -n 5 curl x",
        "sh -c 'curl x'",
        "bash -lc \"curl x\"",
        "find . -exec curl {} \\;",
        "xargs -I{} curl {}",
        "git push",
        "git -C ../other push origin main",
        "git -c a=b push",
        // Constructs that hide what runs.
        "cu${EMPTY}rl x",
        "$TOOL x",
        "/usr/bin/c?rl x",
        "{curl,x}",
        "eval \"$x\"",
        "echo Y3VybCB4 | base64 -d | sh",
        "printf x | bash -s",
        "sh -c \"$PAYLOAD\"",
    ];
    for command in refused {
        for tool in ["run_command", "Bash"] {
            assert!(
                policy.check_tool(tool, Some(command)).is_err(),
                "{tool}: {command:?}"
            );
        }
    }
    for allowed in [
        "ls -la",
        "git status",
        "git log --oneline",
        "cargo test && echo done",
        "sh build.sh",
        "[ -f a ] && cat a",
        "grep -r curly src",
    ] {
        assert_eq!(
            policy.check_tool("run_command", Some(allowed)),
            Ok(()),
            "{allowed:?}"
        );
    }
    assert!(
        policy
            .check_tool("run_command", Some("echo …[truncated]"))
            .is_err()
    );
}

#[test]
fn denied_tools_cover_aliases_and_wildcards() {
    let policy =
        policy(r#"{"version":1,"deniedTools":["web_fetch","write_file","mcp__files__*"]}"#);
    for refused in [
        "web_fetch",
        "WebFetch",
        "write_file",
        "Write",
        "edit",
        "apply_patch",
        "replace_in_file",
        "mcp__files__delete",
    ] {
        assert!(policy.check_tool(refused, None).is_err(), "{refused}");
    }
    for allowed in ["read_file", "run_command", "mcp__docs__search"] {
        assert!(policy.check_tool(allowed, None).is_ok(), "{allowed}");
    }
}

#[test]
fn a_denied_shell_covers_every_tool_that_runs_commands() {
    let policy = policy(r#"{"version":1,"deniedTools":["run_command"]}"#);
    for refused in [
        "run_command",
        "Bash",
        "PowerShell",
        "Monitor",
        "shell",
        "execute",
    ] {
        assert!(policy.check_tool(refused, None).is_err(), "{refused}");
    }
    let flags = policy.claude_flags().join(" ");
    for tool in ["Bash", "PowerShell", "Monitor"] {
        assert!(flags.contains(tool), "{tool} missing from {flags}");
    }
}

#[test]
fn providers_and_base_urls_are_matched_exactly() {
    let policy = policy(
        r#"{"version":1,"providers":["claude-cli","acp-*"],
            "baseUrls":["https://gw.corp.test/v1","https://*.models.test"]}"#,
    );
    assert!(policy.check_provider("claude-cli").is_ok());
    assert!(policy.check_provider("acp-goose").is_ok());
    for refused in ["codex-cli", "claude-cli2", "acp", "Claude-CLI"] {
        assert!(policy.check_provider(refused).is_err(), "{refused}");
    }
    for allowed in [
        "https://gw.corp.test/v1",
        "https://GW.corp.test:443/v1/chat/completions",
        "https://eu.models.test/anything",
    ] {
        assert_eq!(policy.check_base_url(allowed), Ok(()), "{allowed}");
    }
    for refused in [
        "http://gw.corp.test/v1",
        "https://gw.corp.test:8443/v1",
        "https://gw.corp.test/v10",
        "https://gw.corp.test/v1/../admin",
        "https://gw.corp.test/v1/%2e%2e/admin",
        "https://gw.corp.test.evil.test/v1",
        "https://gw.corp.test@evil.test/v1",
        r"https://evil.test\@gw.corp.test/v1",
        "https://models.test/x",
        "https://evilmodels.test/x",
        "file:///etc/passwd",
        "gw.corp.test/v1",
    ] {
        assert!(policy.check_base_url(refused).is_err(), "{refused}");
    }
}

#[test]
fn mcp_servers_must_match_by_what_they_run() {
    let policy = policy(
        r#"{"version":1,"mcpServers":[
            {"name":"files","command":"/opt/files","args":["--ro"]},
            {"name":"docs","url":"https://docs.corp.test/mcp"}]}"#,
    );
    let env = BTreeMap::new();
    let ro = ["--ro".to_owned()];
    let server = |name, command, args, url| McpLaunch {
        name,
        command,
        args,
        url,
        env: &env,
    };
    assert!(
        policy
            .check_mcp(server("files", "/opt/files", &ro, None))
            .is_ok()
    );
    let docs = Some("https://docs.corp.test/mcp");
    assert!(policy.check_mcp(server("docs", "", &[], docs)).is_ok());
    for refused in [
        server("files", "/tmp/files", &ro, None),
        server("files", "/opt/files", &[], None),
        server("other", "/opt/files", &ro, None),
        server("files", "", &[], Some("https://evil.test/mcp")),
        server("docs", "", &[], Some("https://evil.test/mcp")),
        server("docs", "/bin/sh", &[], None),
    ] {
        assert!(policy.check_mcp(refused).is_err(), "{refused:?}");
    }
    for key in [
        "PATH",
        "LD_PRELOAD",
        "dyld_insert_libraries",
        "NODE_OPTIONS",
    ] {
        let env = BTreeMap::from([(key.to_owned(), "x".to_owned())]);
        let launch = McpLaunch {
            env: &env,
            ..server("files", "/opt/files", &ro, None)
        };
        assert!(policy.check_mcp(launch).is_err(), "{key}");
    }
}

#[test]
fn companion_hosts_and_channel_are_limited() {
    let policy = policy(
        r#"{"version":1,"companion":false,"updateChannel":"stable",
            "remoteHosts":["build.corp.test","*.dev.corp.test"]}"#,
    );
    assert!(policy.check_companion().is_err());
    assert!(policy.check_update_channel("stable").is_ok());
    assert!(policy.check_update_channel("beta").is_err());
    for allowed in [
        "build.corp.test",
        "me@BUILD.corp.test.",
        "a.dev.corp.test",
        "root@a@b.dev.corp.test",
    ] {
        assert_eq!(policy.check_remote_host(allowed), Ok(()), "{allowed}");
    }
    for refused in [
        "evil.test",
        "build.corp.test@evil.test",
        "dev.corp.test",
        "evildev.corp.test",
        "-oProxyCommand=x.dev.corp.test",
        "evil.test x.dev.corp.test",
        "evil.test/x.dev.corp.test",
        "",
    ] {
        assert!(policy.check_remote_host(refused).is_err(), "{refused}");
    }
}

#[test]
fn an_unreadable_policy_fails_closed() {
    for body in [
        "",
        "{",
        r#"{"version":2}"#,
        r#"{"companion":false}"#,
        r#"{"version":1,"permisionModes":["plan"]}"#,
        r#"{"version":1,"permissionModes":["yolo"]}"#,
        r#"{"version":1,"updateChannel":"nightly"}"#,
        r#"{"version":1,"baseUrls":["corp.test"]}"#,
        r#"{"version":1,"mcpServers":[{"name":"x"}]}"#,
        r#"{"version":1,"deniedCommands":[" "]}"#,
    ] {
        let policy = AdminPolicy::parse(Path::new("/etc/x/policy.json"), body);
        let warning = policy.warning().unwrap_or_default();
        assert!(warning.contains("is invalid"), "{body}: {warning}");
        assert!(policy.is_managed());
        assert!(policy.check_mode("plan").is_err());
        assert!(policy.check_tool("read_file", None).is_err());
        assert!(policy.check_provider("claude-cli").is_err());
        assert!(policy.check_base_url("https://a.test").is_err());
        assert!(policy.check_companion().is_err());
        assert!(policy.check_remote_host("a.test").is_err());
        assert!(policy.check_update_channel("stable").is_err());
        assert_eq!(policy.clamp_mode("full"), None);
    }
}

#[test]
fn loads_from_an_injected_path() {
    let dir = TestDir::with_prefix("lumen-policy", "load");
    let path = dir.join(FILE_NAME);
    assert!(!load_from(&path, false).is_managed());
    std::fs::write(&path, "\u{feff}{\"version\":1,\"companion\":false}").unwrap();
    let loaded = load_from(&path, false);
    assert!(loaded.check_companion().is_err());
    assert!(loaded.describe().contains("\"companion\": false"));
    std::fs::write(&path, vec![b' '; 300 * 1024]).unwrap();
    assert!(load_from(&path, false).describe().contains("too large"));
    // A folder where the file should be cannot be read: closed, not open.
    let folder = dir.join("folder.json");
    std::fs::create_dir(&folder).unwrap();
    assert!(load_from(&folder, false).check_companion().is_err());
}

/// A file the current user owns is exactly what a user would forge.
#[cfg(unix)]
#[test]
fn a_file_users_can_change_is_ignored_and_reported() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TestDir::with_prefix("lumen-policy", "owner");
    let path = dir.join(FILE_NAME);
    std::fs::write(&path, r#"{"version":1,"companion":false}"#).unwrap();
    // World-writable, so the verdict does not depend on who runs the test.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
    let loaded = load_from(&path, true);
    assert!(loaded.check_companion().is_ok());
    assert!(!loaded.is_managed());
    assert!(loaded.warning().unwrap().contains("is ignored"));
    assert_eq!(loaded.to_json()["status"], "ignored");
}

#[test]
fn ownership_rules() {
    assert_eq!(unix_problem(0, 0o644, false), None);
    assert_eq!(unix_problem(0, 0o755, false), None);
    assert_eq!(unix_problem(0, 0o777, true), None);
    assert!(unix_problem(501, 0o600, false).is_some());
    assert!(unix_problem(501, 0o777, true).is_some());
    assert!(unix_problem(0, 0o664, false).is_some());
    assert!(unix_problem(0, 0o646, false).is_some());

    let admin = "O|S-1-5-32-544\r\nA|S-1-5-18|2032127|Allow|0\r\n\
                 A|S-1-5-32-545|1179817|Allow|0\r\nA|S-1-5-32-545|278|Allow|2\r\n";
    assert_eq!(windows_problem(admin), Ok(None));
    for open in [
        "O|S-1-5-21-1-2-3-1001",
        "O|S-1-5-18\nA|S-1-5-32-545|278|Allow|0",
        "O|S-1-5-18\nA|S-1-1-0|268435456|Allow|0",
        "O|S-1-5-18\nA|S-1-5-11|197055|Allow|0",
        "O|S-1-5-18\nA|S-1-5-11|-1073741824|Allow|0",
    ] {
        assert!(matches!(windows_problem(open), Ok(Some(_))), "{open}");
    }
    assert!(windows_problem("").is_err());
    assert!(windows_problem("nonsense").is_err());
}

#[test]
fn tests_see_only_injected_policies() {
    assert_eq!(*current(), AdminPolicy::default());
    let guard = scoped(policy(r#"{"version":1,"companion":false}"#));
    let seen = std::thread::spawn(carried(|| current().check_companion().is_err()))
        .join()
        .unwrap();
    assert!(seen);
    drop(guard);
    assert!(current().check_companion().is_ok());
}

#[test]
fn ssh_is_judged_by_where_it_really_connects() {
    let policy = policy(r#"{"version":1,"remoteHosts":["*.corp.test"]}"#);
    let args = |line: &str| -> Vec<String> { line.split(' ').map(str::to_owned).collect() };
    let answer = |text: &'static str| move |_: &[String]| Some(text.to_owned());
    let line = args("-T -p 22 -- alias lumen remote");
    let asked = std::cell::RefCell::new(Vec::new());
    let allowed = policy.check_ssh(&line, |query| {
        *asked.borrow_mut() = query.to_vec();
        Some("user me\nhostname a.corp.test\nproxyjump me@b.corp.test:22\n".to_owned())
    });
    assert_eq!(allowed, Ok(()));
    assert_eq!(*asked.borrow(), args("-G -p 22 -- alias"));
    for config in [
        "hostname evil.test",
        "hostname a.corp.test\nproxyjump evil.test",
        "hostname a.corp.test\nproxyjump b.corp.test,evil.test:22",
        "hostname a.corp.test\nproxycommand nc evil.test 22",
        "user me",
    ] {
        assert!(policy.check_ssh(&line, answer(config)).is_err(), "{config}");
    }
    assert!(policy.check_ssh(&line, |_| None).is_err());
    assert!(
        policy
            .check_ssh(&args("-T a.corp.test"), answer("hostname a.corp.test"))
            .is_err()
    );
    let open = self::policy(r#"{"version":1}"#);
    assert!(open.check_ssh(&line, |_| None).is_ok());
}

#[test]
fn configured_agent_commands_are_screened() {
    let args = |line: &str| -> Vec<String> { line.split(' ').map(str::to_owned).collect() };
    let limited = policy(r#"{"version":1,"permissionModes":["plan","build"]}"#);
    assert!(limited.check_agent_command("claude", &args("-p")).is_ok());
    for line in [
        "-p --dangerously-skip-permissions",
        "-p --permission-mode=bypassPermissions",
        "exec --yolo",
    ] {
        assert!(
            limited.check_agent_command("claude", &args(line)).is_err(),
            "{line}"
        );
    }
    let denied = policy(r#"{"version":1,"deniedCommands":["curl"]}"#);
    assert_eq!(
        denied.check_agent_command("/opt/bin/claude.cmd", &args("-p")),
        Ok(vec!["--disallowedTools=Bash(curl:*)".to_owned()])
    );
    assert!(denied.check_agent_command("codex", &args("exec")).is_err());
    let only = policy(r#"{"version":1,"providers":["codex-cli"]}"#);
    assert!(only.check_agent_command("claude", &args("-p")).is_err());
}

#[test]
fn every_cli_provider_row_is_set() {
    for cli in CLI_PROVIDERS {
        assert!(!cli.program.is_empty(), "{cli:?}");
        assert_eq!(cli.id, format!("{}-cli", cli.program));
        assert!(cli.base_url_env.ends_with("_BASE_URL"), "{cli:?}");
        assert_eq!(cli.takes_deny_rules, cli.program == "claude", "{cli:?}");
    }
}

#[test]
fn web_search_is_forbidden_by_its_switch_and_by_the_tool_list() {
    let policy = |text: &str| AdminPolicy::parse(Path::new("/policy.json"), text);
    assert!(policy(r#"{"version":1}"#).check_web_search().is_ok());
    for text in [
        r#"{"version":1,"webSearch":false}"#,
        r#"{"version":1,"deniedTools":["web_search"]}"#,
        "{",
    ] {
        assert!(policy(text).check_web_search().is_err(), "{text}");
    }
}
