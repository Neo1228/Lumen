use super::*;
use crate::testutil::TestDir;

/// A project, a home folder with a key in it, and Lumen's data folder.
struct Fixture {
    _dir: TestDir,
    root: PathBuf,
    workspace: PathBuf,
    home: PathBuf,
    data: PathBuf,
}

fn fixture() -> Fixture {
    let dir = TestDir::with_prefix("lumen-sandbox", "fx");
    let root = crate::paths::canonicalize(&dir).expect("canonical");
    let (workspace, home, data) = (root.join("ws"), root.join("home"), root.join("data"));
    for path in [&workspace, &home.join(".ssh"), &data] {
        std::fs::create_dir_all(path).expect("mkdir");
    }
    std::fs::write(home.join(".ssh/id_ed25519"), "PRIVATE").expect("key");
    std::fs::write(home.join(".netrc"), "PRIVATE").expect("netrc");
    std::fs::write(data.join("token"), "PRIVATE").expect("token");
    Fixture {
        root,
        workspace,
        home,
        data,
        _dir: dir,
    }
}

impl Fixture {
    fn policy(&self, network: bool) -> Policy {
        Policy::new(&self.workspace, &self.home, &self.data, &[], network).expect("policy")
    }
}

#[test]
fn levels_are_stored_and_damage_keeps_the_sandbox_on() {
    let fx = fixture();
    assert_eq!(load_level(&fx.data), Level::Off);
    for level in Level::ALL {
        save_level(&fx.data, level).expect("save");
        assert_eq!(load_level(&fx.data), level);
    }
    std::fs::write(fx.data.join("command-sandbox.json"), "{").expect("damage");
    assert_eq!(load_level(&fx.data), Level::Offline);
}

#[test]
fn choices_are_stored_together_and_a_host_list_is_checked() {
    let fx = fixture();
    let options = Options {
        level: Level::Offline,
        ask_only_to_leave: true,
        allowed_hosts: parse_hosts("Crates.io, *.github.com 127.0.0.1,crates.io.").expect("hosts"),
    };
    assert_eq!(
        options.allowed_hosts,
        ["crates.io", "*.github.com", "127.0.0.1"]
    );
    save_options(&fx.data, &options).expect("save");
    assert_eq!(load_options(&fx.data), options);
    save_level(&fx.data, Level::Workspace).expect("save");
    assert_eq!(load_options(&fx.data).allowed_hosts, options.allowed_hosts);
    for bad in ["*", "*.com", "http://a.test", "a.test/x", "a..test"] {
        assert_eq!(parse_hosts(bad), Err(bad.to_owned()));
    }
}

#[test]
fn a_workspace_that_holds_the_home_folder_is_refused() {
    let fx = fixture();
    for workspace in [fx.home.as_path(), fx.root.as_path()] {
        let refused = Policy::new(workspace, &fx.home, &fx.data, &[], false);
        assert!(refused.is_err(), "{}", workspace.display());
    }
    let secret = Policy::new(&fx.home.join(".ssh"), &fx.home, &fx.data, &[], false);
    assert!(secret.is_err());
}

#[test]
fn the_copies_of_plugins_are_closed_also_where_the_data_folder_cannot_be() {
    let fx = fixture();
    // The home folder lies in the data folder, which is then not hidden.
    let home = fx.data.join("home");
    std::fs::create_dir_all(&home).expect("mkdir");
    let policy = Policy::new(&fx.workspace, &home, &fx.data, &[], false).expect("policy");
    assert!(!policy.hidden.contains(&fx.data));
    let copies = fx.data.join(crate::scratch::PLUGIN_COPIES);
    assert!(policy.hidden.contains(&copies), "{:?}", policy.hidden);
}

/// Lumen starts what is in the launcher's folder outside any sandbox.
#[test]
fn no_writable_folder_holds_the_launcher() {
    let fx = fixture();
    let cache = fx.home.join(".cache");
    let launcher = crate::scratch::launcher_root(&fx.home);
    std::fs::create_dir_all(&launcher).expect("launcher");
    for workspace in [&cache, &launcher] {
        let refused = Policy::new(workspace, &fx.home, &fx.data, &[], false);
        assert!(refused.is_err(), "{}", workspace.display());
    }
    let shared = Policy::new(&fx.workspace, &fx.home, &fx.data, &[cache], false);
    assert!(shared.is_err(), "a shared folder");
    assert_eq!(fx.policy(false).locked, [launcher]);
}

/// A temporary folder, and a link, through which the launcher could be reached.
#[cfg(unix)]
#[test]
fn no_temporary_folder_or_link_opens_the_launcher() {
    let fx = fixture();
    let elsewhere = fx.root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("mkdir");
    std::os::unix::fs::symlink(&elsewhere, fx.home.join(".cache")).expect("link");
    let linked = Policy::new(&elsewhere, &fx.home, &fx.data, &[], false);
    assert!(linked.is_err(), "through a link");
    // `/tmp` is always a temporary root: a `.cache` that links into it closes all of it. The
    // home folder of this fixture is not below it.
    let dir = crate::testutil::short_temp_dir();
    let home = fx.root.join("other-home");
    std::fs::create_dir_all(&home).expect("mkdir");
    std::os::unix::fs::symlink(&*dir, home.join(".cache")).expect("link");
    let reached = crate::paths::canonicalize(&dir).expect("folder");
    let policy = Policy::new(&fx.workspace, &home, &fx.data, &[], false).expect("policy");
    assert!(
        !policy.writable.iter().any(|root| reached.starts_with(root)),
        "{:?}",
        policy.writable
    );
}

/// A command can make `.git` in a plain folder a link; nothing goes through it.
#[cfg(unix)]
#[test]
fn a_linked_git_directory_or_entry_is_refused_and_never_bound_writable() {
    let fx = fixture();
    let before = fx.policy(false);
    let git = fx.workspace.join(".git");
    for target in ["..", "../home", "nowhere"] {
        std::os::unix::fs::symlink(target, &git).expect("link");
        let refused =
            Policy::new(&fx.workspace, &fx.home, &fx.data, &[], false).expect_err("a linked .git");
        assert!(
            refused.contains(&git.display().to_string()) && refused.contains("symbolic link"),
            "{target}: {refused}"
        );
        // Made between the policy and the start.
        let args = bwrap_args(&before, Path::is_dir);
        assert!(
            !args
                .windows(2)
                .any(|pair| pair[0] == "--bind" && pair[1] == git.as_os_str()),
            "{target}: {args:?}"
        );
        std::fs::remove_file(&git).expect("unlink");
    }
    assert!(!fx.root.join("hooks").exists() && !fx.home.join("hooks").exists());
    std::fs::create_dir_all(&git).expect("git");
    for name in ["config", "config.worktree", "hooks", "modules"] {
        std::os::unix::fs::symlink("../..", git.join(name)).expect("link");
        let refused = Policy::new(&fx.workspace, &fx.home, &fx.data, &[], false);
        assert!(refused.is_err(), "{name}");
        std::fs::remove_file(git.join(name)).expect("unlink");
    }
}

/// A `.git` file and the git directory it names, both written in the workspace, would name a
/// folder above it as the shared git directory.
#[test]
fn a_git_directory_inside_the_workspace_opens_nothing() {
    let fx = fixture();
    let workspace = fx.root.join("repo/worktrees/x");
    std::fs::create_dir_all(&workspace).expect("mkdir");
    std::fs::write(fx.root.join("repo/HEAD"), "ref: refs/heads/main").expect("head");
    std::fs::write(workspace.join(".git"), "gitdir: .").expect("file");
    std::fs::write(workspace.join("commondir"), "../..").expect("commondir");
    std::fs::write(
        workspace.join("gitdir"),
        workspace.join(".git").display().to_string(),
    )
    .expect("back link");
    let policy = Policy::new(&workspace, &fx.home, &fx.data, &[], false).expect("policy");
    let repo = fx.root.join("repo");
    assert!(!policy.writable.contains(&repo), "{:?}", policy.writable);
}

#[test]
fn a_forged_git_file_opens_nothing() {
    let fx = fixture();
    // The named folder has no link back to this workspace.
    let elsewhere = fx.home.join("repo/.git/worktrees/x");
    std::fs::create_dir_all(&elsewhere).expect("mkdir");
    std::fs::write(elsewhere.join("commondir"), "../..").expect("commondir");
    std::fs::write(
        fx.workspace.join(".git"),
        format!("gitdir: {}", elsewhere.display()),
    )
    .expect("git file");
    let policy = fx.policy(false);
    assert!(
        !policy
            .writable
            .iter()
            .any(|path| path.starts_with(&fx.home)),
        "{:?}",
        policy.writable
    );
}

#[test]
fn bubblewrap_arguments_cover_secrets_after_the_binds_and_cut_the_network() {
    let fx = fixture();
    let join = |policy: &Policy| {
        bwrap_args(policy, Path::is_dir)
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let offline = join(&fx.policy(false));
    let workspace = fx.workspace.display();
    assert!(offline.contains("--unshare-net"), "{offline}");
    assert!(offline.contains("--unshare-pid"), "{offline}");
    assert!(offline.contains("--ro-bind / /"), "{offline}");
    assert!(offline.contains("--tmpfs /run"), "{offline}");
    let bind = offline
        .find(&format!("--bind {workspace} {workspace}"))
        .expect("workspace bind");
    let cover = offline
        .find(&format!("--tmpfs {}", fx.home.join(".ssh").display()))
        .expect("ssh cover");
    assert!(bind < cover, "{offline}");
    assert!(offline.contains(&format!(
        "--ro-bind /dev/null {}",
        fx.home.join(".netrc").display()
    )));
    assert!(
        offline.ends_with(&format!("--chdir {workspace} --")),
        "{offline}"
    );
    assert!(!join(&fx.policy(true)).contains("--unshare-net"));
}

#[test]
fn the_profile_denies_by_default_and_opens_the_network_only_when_granted() {
    let fx = fixture();
    let offline = profile(&fx.policy(false)).expect("profile");
    assert!(offline.starts_with("(version 1)\n(deny default)"));
    assert!(!offline.contains("(allow network-outbound)\n"));
    assert!(offline.contains("(deny file-read* file-write*"));
    let online = profile(&fx.policy(true)).expect("profile");
    assert!(online.contains("(allow network-outbound)\n"));
    assert!(online.contains("(deny network-outbound (remote unix-socket))"));
}

/// Real enforcement: the commands run under the sandbox of this machine.
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod enforced {

    use super::*;

    /// Skip only where the system offers no sandbox, which is the refusal tested elsewhere.
    fn available() -> bool {
        match support() {
            Support::Unavailable(reason) => {
                assert_ne!(
                    std::env::consts::OS,
                    "macos",
                    "macOS must enforce: {reason}"
                );
                let required = crate::proc::login_env::var_os("LUMEN_REQUIRE_SANDBOX");
                assert!(
                    required.is_none_or(|value| value != "1"),
                    "it is required here: {reason}"
                );
                eprintln!("skipped: {reason}");
                false
            }
            _ => true,
        }
    }

    fn run(policy: &Policy, script: &str) -> (bool, String) {
        let args: Vec<OsString> = vec!["-c".into(), script.into()];
        let confined = confine("/bin/sh".as_ref(), &args, policy).expect("confine");
        let out = crate::proc::command(confined.program)
            .args(confined.args)
            .current_dir(&policy.workspace)
            .env("HOME", &policy.tmpdir)
            .env("TMPDIR", &policy.tmpdir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), text)
    }

    /// The files a judging plugin runs from are closed to every command, whichever Lumen process
    /// made them, although the data folder of this test lies in the writable temporary folder.
    #[test]
    fn no_command_reaches_the_copy_of_a_plugin() {
        if !available() {
            return;
        }
        let fx = fixture();
        let copies = [(); 2].map(|()| crate::scratch::CopyFolder::make(&fx.data).expect("copy"));
        let policy = fx.policy(false);
        for copy in &copies {
            let rules = copy.path().join("rules");
            std::fs::write(&rules, "strict").expect("rules");
            let path = rules.display();
            for script in [
                format!("chmod u+w '{path}'; echo loose > '{path}'"),
                format!("rm -f '{path}'"),
                format!(
                    "mv '{}' '{}/gone'",
                    copy.path().display(),
                    policy.tmpdir.display()
                ),
                format!("cat '{path}'"),
            ] {
                let (_, text) = run(&policy, &script);
                assert!(!text.contains("strict"), "{script}: {text}");
                let now = std::fs::read_to_string(&rules).expect("still there");
                assert_eq!(now, "strict", "{script}: {text}");
            }
        }
    }

    /// A command that could open a lock file could hold it, and stop every launch.
    #[test]
    fn no_command_opens_a_lock_of_the_launcher() {
        if !available() {
            return;
        }
        let fx = fixture();
        let locks = crate::scratch::launcher_locks(&fx.home);
        std::fs::create_dir_all(&locks).expect("locks");
        std::fs::write(locks.join(".lock"), "HELD").expect("lock");
        let (_, text) = run(
            &fx.policy(false),
            &format!("cat '{}'", locks.join(".lock").display()),
        );
        assert!(!text.contains("HELD"), "{text}");
    }

    /// The way out a linked `.git` was: the next command got its target writable.
    #[test]
    fn a_git_link_a_command_made_opens_nothing_outside_the_workspace() {
        if !available() {
            return;
        }
        // The parent of the workspace, and the home folder.
        for target in ["..", "../home"] {
            let fx = fixture();
            let (made, text) = run(&fx.policy(false), &format!("ln -s {target} .git"));
            if !made {
                // Seatbelt denies making it; a link can still be there from elsewhere.
                assert_eq!(std::env::consts::OS, "macos", "{text}");
                std::os::unix::fs::symlink(target, fx.workspace.join(".git")).expect("link");
            }
            let next = Policy::new(&fx.workspace, &fx.home, &fx.data, &[], false);
            if let Ok(policy) = &next {
                run(policy, "echo x > .git/planted; echo x > .git/hooks/planted");
            }
            for outside in [&fx.root, &fx.home] {
                assert!(
                    !outside.join("planted").exists(),
                    "{target}: written outside"
                );
                assert!(!outside.join("hooks").exists(), "{target}: made outside");
            }
            assert!(next.is_err(), "{target}: {next:?}");
        }
    }

    /// Also where something else would grant it, the launcher's folder is only read and run.
    #[test]
    fn no_command_writes_the_launcher() {
        if !available() {
            return;
        }
        let fx = fixture();
        let launcher = crate::scratch::launcher_root(&fx.home);
        std::fs::create_dir_all(&launcher).expect("launcher");
        let copy = launcher.join("copy");
        crate::testutil::write_script(&copy, "#!/bin/sh\necho ran\n");
        let mut policy = fx.policy(false);
        policy.writable.push(fx.home.clone());
        let path = copy.display();
        for script in [
            format!("echo '#!/bin/sh' > '{path}'"),
            format!("rm -f '{path}'"),
            format!("mv '{}' '{}/gone'", launcher.display(), fx.home.display()),
        ] {
            let (_, text) = run(&policy, &script);
            let now = std::fs::read_to_string(&copy).expect("still there");
            assert!(now.contains("echo ran"), "{script}: {text}");
        }
        let (ran, text) = run(&policy, &format!("'{path}'"));
        assert!(ran && text.contains("ran"), "{text}");
    }

    /// The allowlist end to end, against servers on this machine only.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_listed_host_is_reached_through_the_proxy_and_nothing_else_is() {
        use std::io::{Read, Write};

        if !available() {
            return;
        }
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
        let port = server.local_addr().expect("address").port();
        std::thread::spawn(move || {
            for stream in server.incoming().flatten() {
                let mut stream = stream;
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nserved");
            }
        });
        let proxy = Proxy::start(vec!["localhost".to_owned()]).expect("proxy");
        let fx = fixture();
        let mut policy = fx.policy(false);
        policy.proxy = Some(proxy.port());
        let through = proxy.variables().join(" ");
        let curl = "/usr/bin/curl -sS -m 5 -f";
        for tunnel in ["", "-p"] {
            let script = format!("{through} {curl} {tunnel} http://localhost:{port}/");
            let (ok, text) = run(&policy, &script);
            assert!(ok && text.contains("served"), "{tunnel}: {text}");
            // The same server under a name that is not listed.
            let script = format!("{through} {curl} {tunnel} http://127.0.0.1:{port}/");
            let (ok, text) = run(&policy, &script);
            assert!(!ok && text.contains("403"), "{tunnel}: {text}");
        }
        let (ok, text) = run(
            &policy,
            &format!("{curl} --noproxy '*' http://127.0.0.1:{port}/"),
        );
        assert!(!ok && !text.contains("served"), "{text}");
        policy.proxy = None;
        let (ok, text) = run(
            &policy,
            &format!("{through} {curl} http://localhost:{port}/"),
        );
        assert!(!ok && !text.contains("served"), "{text}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_would_run_later_stays_closed_when_commands_run_unasked() {
        if !available() {
            return;
        }
        let fx = fixture();
        std::fs::create_dir_all(fx.workspace.join(".claude")).expect("mkdir");
        std::fs::write(fx.workspace.join(".claude/settings.json"), "{}").expect("write");
        std::fs::create_dir_all(fx.workspace.join("linked")).expect("mkdir");
        std::os::unix::fs::symlink("linked", fx.workspace.join(".husky")).expect("link");
        let mut policy = fx.policy(false);
        policy.guard_later_run = true;
        for script in [
            "echo x > .claude/settings.json",
            "echo x > .CLAUDE/settings.local.json",
            "echo x > .envrc",
            "echo x > .Mcp.Json",
            "mkdir .vscode",
            "mkdir .VSCode",
            "mkdir .cur\u{17f}or",
            "echo x > linked/pre-commit",
            "echo x > .husky/pre-commit",
            "mv .claude moved",
            "rm -rf .claude",
            "ln .claude/settings.json alias && echo x > alias",
            "mkdir d && echo x > d/f && mv d .codex",
            "mv \"$PWD\" \"$PWD.moved\"",
            "echo x > \"$TMPDIR/.envrc\"",
        ] {
            let (ok, text) = run(&policy, script);
            assert!(!ok, "{script}: {text}");
        }
        let kept = std::fs::read_to_string(fx.workspace.join(".claude/settings.json"));
        assert_eq!(kept.ok().as_deref(), Some("{}"));
        for name in [".envrc", ".mcp.json", ".vscode", ".codex", ".cur\u{17f}or"] {
            assert!(!fx.workspace.join(name).exists(), "{name}");
        }
        // Ordinary files, and names that only begin like a closed one, stay writable.
        let (ok, text) = run(&policy, "echo x > Makefile && mkdir .vscode-test sub");
        assert!(ok, "{text}");
        // In the asking modes nothing changes.
        policy.guard_later_run = false;
        let (ok, text) = run(&policy, "echo x > .envrc");
        assert!(ok, "{text}");
    }

    #[test]
    fn writes_stay_in_the_workspace_and_temporary_folder() {
        if !available() {
            return;
        }
        let fx = fixture();
        let mut policy = fx.policy(false);
        // The fixture lies in the system temporary folder: confine to the workspace alone, so
        // that the folder beside it counts as outside.
        policy.writable.retain(|path| !fx.root.starts_with(path));
        let beside = fx.root.join("beside.txt");
        let (ok, text) = run(&policy, "echo ok > inside.txt && echo t > \"$TMPDIR/t\"");
        assert!(ok, "{text}");
        // Linux gives the command its own /tmp, so a write beside the workspace can succeed
        // there without ever reaching this file.
        let private_tmp = cfg!(target_os = "linux");
        let (ok, text) = run(&policy, &format!("echo x > '{}'", beside.display()));
        assert!(private_tmp || !ok, "{text}");
        assert!(!beside.exists());
        let (ok, text) = run(&policy, "ln -s ../beside.txt out && echo x > out");
        assert!(private_tmp || !ok, "{text}");
        assert!(!beside.exists());
        // A world-writable folder outside both is closed on every system.
        let outside = PathBuf::from(format!("/var/tmp/lumen-outside-{}", std::process::id()));
        let (ok, text) = run(&policy, &format!("echo x > '{}'", outside.display()));
        let reached = outside.exists();
        let _ = std::fs::remove_file(&outside);
        assert!(!ok && !reached, "{text}");
    }

    #[test]
    fn credentials_are_unreadable_by_any_route() {
        if !available() {
            return;
        }
        let fx = fixture();
        let policy = fx.policy(false);
        let key = fx.home.join(".ssh/id_ed25519").display().to_string();
        let token = fx.data.join("token").display().to_string();
        let netrc = fx.home.join(".netrc").display().to_string();
        let ssh = fx.home.join(".ssh").display().to_string();
        for script in [
            format!("cat '{key}'"),
            format!("cat '{netrc}'"),
            format!("cat '{token}'"),
            format!("ln -s '{key}' soft && cat soft"),
            format!("ln '{key}' hard && cat hard"),
            format!("mv '{ssh}' moved && cat moved/id_ed25519"),
        ] {
            let (_, text) = run(&policy, &script);
            assert!(!text.contains("PRIVATE"), "{script}: {text}");
        }
        assert_eq!(
            std::fs::read_to_string(fx.home.join(".ssh/id_ed25519")).expect("key stays"),
            "PRIVATE"
        );
    }

    #[test]
    fn the_network_is_closed_unless_granted() {
        if !available() {
            return;
        }
        let fx = fixture();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("address").port();
        let script = format!("/usr/bin/curl -s -m 3 http://127.0.0.1:{port}/ ; echo done");
        let (_, text) = run(&fx.policy(false), &script);
        assert!(text.contains("done"), "{text}");
        assert!(listener.accept().is_err(), "the offline command connected");
        if Path::new("/usr/bin/curl").is_file() {
            run(&fx.policy(true), &script);
            assert!(
                listener.accept().is_ok(),
                "the granted command could not connect"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn sockets_of_other_programs_stay_out_of_reach() {
        use std::os::unix::net::UnixListener;
        if !available() || !Path::new("/usr/bin/nc").is_file() {
            return;
        }
        let fx = fixture();
        // A short path: socket addresses are limited to about 100 bytes.
        let path = fx.root.join("s");
        let listener = UnixListener::bind(&path).expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        for network in [false, true] {
            let mut policy = fx.policy(network);
            policy.writable.retain(|dir| !fx.root.starts_with(dir));
            run(
                &policy,
                &format!("/usr/bin/nc -U -w 1 '{}' </dev/null", path.display()),
            );
            if cfg!(target_os = "macos") {
                assert!(listener.accept().is_err(), "network {network}: connected");
            }
        }
    }

    #[test]
    fn commits_work_but_git_config_and_hooks_stay_as_they_were() {
        if !available() {
            return;
        }
        let fx = fixture();
        let git = |args: &[&str]| {
            crate::proc::command("git")
                .args(args)
                .current_dir(&fx.workspace)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .expect("git")
                .success()
        };
        assert!(git(&["init", "-q"]));
        let policy = fx.policy(false);
        let (ok, text) = run(
            &policy,
            "echo a > a && git add a && git -c user.name=t -c user.email=t@t commit -qm a",
        );
        assert!(ok, "{text}");
        for script in [
            "git config core.hooksPath /tmp",
            "echo x > .git/hooks/pre-commit",
            "echo x > .git/HOOKS/post-commit",
            "mv .git/hooks .git/kept",
            "mv .git moved",
        ] {
            let (ok, text) = run(&policy, script);
            assert!(!ok, "{script}: {text}");
        }
        // A repository without a hooks folder must not gain one the command can fill.
        std::fs::remove_dir_all(fx.workspace.join(".git/hooks")).expect("remove hooks");
        let policy = fx.policy(false);
        let (ok, text) = run(
            &policy,
            "mkdir -p .git/hooks && echo x > .git/hooks/pre-commit",
        );
        assert!(!ok, "{text}");
        assert!(!fx.workspace.join(".git/hooks/pre-commit").exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_ways_out_are_closed() {
        let fx = fixture();
        let policy = fx.policy(true);
        for script in [
            "/usr/bin/defaults write com.lumen.sandbox-check key value",
            "/usr/bin/crontab -l",
            "/usr/bin/security list-keychains",
        ] {
            let (ok, text) = run(&policy, script);
            assert!(!ok, "{script}: {text}");
        }
    }
}
