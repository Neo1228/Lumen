//! Host API behaviour: grants, denials, scopes, limits, audit.

use super::audit::AuditEntry;
use super::host::{HostError, code, method_table};
use super::testkit::{FakeNet, fixture};
use serde_json::{Value, json};
use std::fs;

fn denied(result: &Result<Value, HostError>) -> bool {
    matches!(result, Err(err) if err.code == code::DENIED)
}

fn outcomes(entries: &[AuditEntry]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|e| (e.method.clone(), e.outcome.clone()))
        .collect()
}

#[test]
fn ungranted_capabilities_are_denied_and_audited() {
    let f = fixture(json!(["storage:own"]), "1.0", json!({}), FakeNet::default());
    for (method, params) in [
        ("secrets.get", json!({"key": "k"})),
        ("terminal.sendText", json!({"text": "rm -rf /"})),
        ("workspace.readContext", json!({})),
        ("notifications.show", json!({"body": "x"})),
        ("fs.read", json!({"root": "workspace", "path": "a"})),
    ] {
        let result = f.ctx.dispatch(method, &params);
        assert!(
            matches!(&result, Err(err) if err.code == code::DENIED || err.code == code::NOT_DECLARED),
            "{method}: {result:?}"
        );
    }
    let entries = f.audit().tail(Some("probe"), 20);
    assert!(entries.iter().all(|e| e.outcome == "denied"), "{entries:?}");
    assert_eq!(entries.len(), 5);
    assert!(
        f.bridge.drain_effects().is_empty(),
        "nothing reached the app"
    );
}

#[test]
fn methods_newer_than_the_declared_api_are_refused() {
    let f = fixture(
        json!(["storage:own", {"kind": "net:fetch", "hosts": ["a.dev"]}]),
        "1.3",
        json!({}),
        FakeNet::default(),
    );
    let result = f.ctx.dispatch("agent.listSessions", &json!({}));
    assert!(
        matches!(&result, Err(err) if err.code == code::NOT_DECLARED),
        "{result:?}"
    );
    let result = f.ctx.dispatch("process.run", &json!({"program": "git"}));
    assert!(
        matches!(&result, Err(err) if err.code == code::NOT_DECLARED),
        "{result:?}"
    );
    assert!(
        matches!(f.ctx.dispatch("nope.method", &json!({})), Err(err) if err.code == code::METHOD_NOT_FOUND)
    );
}

#[test]
fn storage_settings_and_secrets_round_trip_and_stay_private() {
    let f = fixture(
        json!(["storage:own", "secrets:own", "settings:own"]),
        "1.1",
        json!({"contributes": {"settings": [{"key": "mode", "title": "Mode", "type": "string", "enum": ["a", "b"], "default": "a"}]}}),
        FakeNet::default(),
    );
    assert_eq!(
        f.ctx
            .dispatch("storage.set", &json!({"key": "n", "value": [1, 2]})),
        Ok(json!({}))
    );
    assert_eq!(
        f.ctx.dispatch("storage.get", &json!({"key": "n"})),
        Ok(json!({"value": [1, 2]}))
    );
    assert_eq!(
        f.ctx.dispatch("storage.keys", &json!({})),
        Ok(json!({"keys": ["n"]}))
    );
    assert_eq!(
        f.ctx
            .dispatch("secrets.set", &json!({"key": "tok", "value": "hunter2"})),
        Ok(json!({}))
    );
    assert_eq!(
        f.ctx.dispatch("secrets.get", &json!({"key": "tok"})),
        Ok(json!({"value": "hunter2"}))
    );
    assert!(f.ctx.dispatch("secrets.protection", &json!({})).is_ok());
    assert_eq!(
        f.ctx.dispatch("settings.get", &json!({"key": "mode"})),
        Ok(json!({"value": "a"}))
    );
    assert!(
        f.ctx
            .dispatch("settings.set", &json!({"key": "mode", "value": "c"}))
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch("settings.set", &json!({"key": "mode", "value": "b"}))
            .is_ok()
    );
    assert!(
        f.ctx
            .dispatch("settings.get", &json!({"key": "undeclared"}))
            .is_err()
    );
    let log = fs::read_to_string(f.audit().path()).unwrap_or_default();
    assert!(
        !log.contains("hunter2"),
        "secret values never reach the audit log"
    );
    assert!(log.contains("\"detail\":\"tok\""), "the key name does");
}

#[test]
fn fs_is_scoped_to_granted_roots() {
    let f = fixture(
        json!([{"kind": "fs:read", "roots": ["workspace"]}, {"kind": "fs:write", "roots": ["plugin-data"]}]),
        "1.2",
        json!({}),
        FakeNet::default(),
    );
    assert!(fs::write(f.dir.join("work").join("a.txt"), "hello").is_ok());
    assert_eq!(
        f.ctx
            .dispatch("fs.read", &json!({"root": "workspace", "path": "a.txt"})),
        Ok(json!({"text": "hello", "size": 5, "truncated": false}))
    );
    // Read of an ungranted root, write to a read-only root, traversal, absolute paths.
    assert!(denied(&f.ctx.dispatch(
        "fs.read",
        &json!({"root": "plugin-data", "path": "x"})
    )));
    assert!(denied(&f.ctx.dispatch(
        "fs.write",
        &json!({"root": "workspace", "path": "b.txt", "text": "x"})
    )));
    for bad in ["../escape.txt", "/etc/passwd", "a/../../b", "a\\b", "C:/x"] {
        let result = f
            .ctx
            .dispatch("fs.read", &json!({"root": "workspace", "path": bad}));
        assert!(result.is_err(), "{bad}");
    }
    assert!(!f.dir.join("escape.txt").exists());
    // Allowed write into plugin-data, then it is there; .git is never writable.
    assert!(f.ctx.dispatch("fs.write", &json!({"root": "plugin-data", "path": "out/b.txt", "text": "x", "createDirs": true})).is_ok());
    assert_eq!(
        fs::read_to_string(
            f.dir
                .join("data")
                .join("plugins-data")
                .join("probe")
                .join("out")
                .join("b.txt")
        )
        .ok()
        .as_deref(),
        Some("x")
    );
    let entries = f.audit().tail(None, 50);
    assert!(outcomes(&entries).contains(&("fs.read".to_owned(), "allowed".to_owned())));
    assert!(outcomes(&entries).contains(&("fs.write".to_owned(), "denied".to_owned())));
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_escape_a_root() {
    let f = fixture(
        json!([{"kind": "fs:read", "roots": ["workspace"]}, {"kind": "fs:write", "roots": ["workspace"]}]),
        "1.2",
        json!({}),
        FakeNet::default(),
    );
    let outside = f.dir.join("outside");
    assert!(fs::create_dir_all(&outside).is_ok());
    assert!(fs::write(outside.join("secret.txt"), "top secret").is_ok());
    assert!(std::os::unix::fs::symlink(&outside, f.dir.join("work").join("link")).is_ok());
    assert!(
        std::os::unix::fs::symlink(
            outside.join("secret.txt"),
            f.dir.join("work").join("file-link")
        )
        .is_ok()
    );
    assert!(denied(&f.ctx.dispatch(
        "fs.read",
        &json!({"root": "workspace", "path": "link/secret.txt"})
    )));
    assert!(denied(&f.ctx.dispatch(
        "fs.read",
        &json!({"root": "workspace", "path": "file-link"})
    )));
    assert!(denied(&f.ctx.dispatch(
        "fs.write",
        &json!({"root": "workspace", "path": "link/new.txt", "text": "x"})
    )));
    assert!(!outside.join("new.txt").exists());
    assert!(denied(&f.ctx.dispatch(
        "fs.write",
        &json!({"root": "workspace", "path": ".git/hooks/pre-commit", "text": "x"})
    )));
}

#[test]
fn fs_list_stat_remove_and_limits() {
    let f = fixture(
        json!([{"kind": "fs:read", "roots": ["workspace"]}, {"kind": "fs:write", "roots": ["workspace"]}]),
        "1.2",
        json!({}),
        FakeNet::default(),
    );
    assert!(
        f.ctx
            .dispatch(
                "fs.write",
                &json!({"root": "workspace", "path": "d/x.txt", "text": "1", "createDirs": true})
            )
            .is_ok()
    );
    let listed = f
        .ctx
        .dispatch("fs.list", &json!({"root": "workspace", "path": "d"}));
    assert_eq!(
        listed.map(|v| v["entries"][0]["name"].clone()),
        Ok(json!("x.txt"))
    );
    assert_eq!(
        f.ctx
            .dispatch("fs.stat", &json!({"root": "workspace", "path": "d"}))
            .map(|v| v["kind"].clone()),
        Ok(json!("dir"))
    );
    assert!(
        f.ctx
            .dispatch("fs.remove", &json!({"root": "workspace", "path": "d"}))
            .is_err(),
        "a non-empty folder needs recursive"
    );
    assert!(
        f.ctx
            .dispatch(
                "fs.remove",
                &json!({"root": "workspace", "path": "d", "recursive": true})
            )
            .is_ok()
    );
    assert!(denied(&f.ctx.dispatch(
        "fs.remove",
        &json!({"root": "workspace", "path": "."})
    )));
    assert!(f.ctx.dispatch("fs.write", &json!({"root": "workspace", "path": "big", "text": "x".repeat(4 * 1024 * 1024 + 1)})).is_err());
    assert!(
        f.ctx
            .dispatch(
                "fs.write",
                &json!({"root": "workspace", "path": "both", "text": "x", "hex": "00"})
            )
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch(
                "fs.write",
                &json!({"root": "workspace", "path": "bin", "hex": "00ff"})
            )
            .is_ok()
    );
    assert_eq!(
        f.ctx
            .dispatch(
                "fs.read",
                &json!({"root": "workspace", "path": "bin", "encoding": "hex"})
            )
            .map(|v| v["hex"].clone()),
        Ok(json!("00ff"))
    );
}

#[test]
fn net_fetch_checks_hosts_scheme_and_private_addresses() {
    let net = FakeNet::default()
        .with_host("api.acme.dev", [93, 184, 216, 34])
        .with_host("evil.acme.dev", [10, 0, 0, 5])
        .reply(200, &[("content-type", "text/plain")], "pong");
    let f = fixture(
        json!([{"kind": "net:fetch", "hosts": ["api.acme.dev", "evil.acme.dev"]}]),
        "1.3",
        json!({}),
        net,
    );
    let ok = f
        .ctx
        .dispatch("net.fetch", &json!({"url": "https://api.acme.dev/ping"}));
    assert_eq!(
        ok.as_ref().map(|v| v["body"].clone()),
        Ok(json!("pong")),
        "{ok:?}"
    );
    assert_eq!(f.net.requests()[0].addrs.len(), 1);
    // Not granted, plain http, private address (granted host resolving to 10.0.0.5).
    assert!(denied(&f.ctx.dispatch(
        "net.fetch",
        &json!({"url": "https://other.acme.dev/"})
    )));
    assert!(
        f.ctx
            .dispatch("net.fetch", &json!({"url": "http://api.acme.dev/"}))
            .is_err()
    );
    assert!(denied(&f.ctx.dispatch(
        "net.fetch",
        &json!({"url": "https://evil.acme.dev/"})
    )));
    assert!(
        f.ctx
            .dispatch(
                "net.fetch",
                &json!({"url": "https://api.acme.dev/", "headers": {"Host": "x"}})
            )
            .is_err()
    );
    assert_eq!(
        f.net.requests().len(),
        1,
        "refused calls never reach the client"
    );
    let log = f.audit().tail(None, 20);
    assert!(
        log.iter()
            .any(|e| e.outcome == "denied" && e.detail.contains("other.acme.dev"))
    );
}

#[test]
fn net_redirects_are_rechecked_per_hop() {
    let net = FakeNet::default()
        .with_host("api.acme.dev", [93, 184, 216, 34])
        .with_host("other.acme.dev", [93, 184, 216, 35])
        .reply(302, &[("location", "https://other.acme.dev/x")], "")
        .reply(302, &[("location", "https://api.acme.dev/final")], "")
        .reply(200, &[], "done");
    let f = fixture(
        json!([{"kind": "net:fetch", "hosts": ["api.acme.dev"]}]),
        "1.3",
        json!({}),
        net,
    );
    // First hop redirects to a host outside the grant: denied before any second request.
    let result = f.ctx.dispatch(
        "net.fetch",
        &json!({"url": "https://api.acme.dev/start", "headers": {"Authorization": "Bearer t"}}),
    );
    assert!(denied(&result), "{result:?}");
    assert_eq!(f.net.requests().len(), 1);

    let net = FakeNet::default()
        .with_host("api.acme.dev", [93, 184, 216, 34])
        .reply(307, &[("location", "/next")], "")
        .reply(200, &[], "ok");
    let f = fixture(
        json!([{"kind": "net:fetch", "hosts": ["api.acme.dev"]}]),
        "1.3",
        json!({}),
        net,
    );
    let result = f.ctx.dispatch(
        "net.fetch",
        &json!({"url": "https://api.acme.dev/start", "headers": {"Authorization": "Bearer t"}}),
    );
    assert_eq!(result.map(|v| v["body"].clone()), Ok(json!("ok")));
    let seen = f.net.requests();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].headers.iter().any(|(k, _)| k == "Authorization"));
}

#[test]
fn open_external_needs_a_granted_host() {
    let f = fixture(
        json!([{"kind": "net:fetch", "hosts": ["docs.acme.dev"]}]),
        "1.10",
        json!({}),
        FakeNet::default(),
    );
    assert!(
        f.ctx
            .dispatch(
                "shell.openExternal",
                &json!({"url": "https://docs.acme.dev/a"})
            )
            .is_ok()
    );
    assert!(denied(&f.ctx.dispatch(
        "shell.openExternal",
        &json!({"url": "https://evil.dev/a"})
    )));
    assert!(
        f.ctx
            .dispatch("shell.openExternal", &json!({"url": "file:///etc/passwd"}))
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch("shell.openExternal", &json!({"url": "javascript:alert(1)"}))
            .is_err()
    );
    assert_eq!(f.bridge.drain_effects().len(), 1);
}

#[test]
fn app_actions_queue_effects_after_validation() {
    let f = fixture(
        json!([
            "notifications:show",
            "terminal:send",
            "workspace:read",
            "workspace:write"
        ]),
        "1.6",
        json!({}),
        FakeNet::default(),
    );
    assert!(
        f.ctx
            .dispatch("notifications.show", &json!({"body": "built"}))
            .is_ok()
    );
    assert!(
        f.ctx
            .dispatch("notifications.show", &json!({"body": ""}))
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch("commands.run", &json!({"command": "help"}))
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch("commands.run", &json!({"command": "/help"}))
            .is_ok()
    );
    assert!(
        f.ctx
            .dispatch("terminal.sendText", &json!({"text": "ls", "enter": true}))
            .is_ok()
    );
    f.bridge
        .publish("workspace.readContext", json!({"branch": "main"}));
    assert_eq!(
        f.ctx.dispatch("workspace.readContext", &json!({})),
        Ok(json!({"branch": "main"}))
    );
    let effects = f.bridge.drain_effects();
    assert_eq!(
        effects
            .iter()
            .map(|e| e.method.as_str())
            .collect::<Vec<_>>(),
        ["notifications.show", "commands.run", "terminal.sendText"]
    );
    assert_eq!(effects[0].params["title"], "Probe");
}

#[test]
fn notifications_are_rate_limited() {
    let f = fixture(
        json!(["notifications:show"]),
        "1.0",
        json!({}),
        FakeNet::default(),
    );
    for _ in 0..10 {
        assert!(
            f.ctx
                .dispatch("notifications.show", &json!({"body": "x"}))
                .is_ok()
        );
    }
    assert!(
        matches!(f.ctx.dispatch("notifications.show", &json!({"body": "x"})), Err(err) if err.code == code::RATE_LIMITED)
    );
}

#[test]
fn ui_and_status_updates_only_touch_declared_items() {
    let extra = json!({"contributes": {
        "commands": [{"id": "go", "title": "Go"}],
        "panels": [{"id": "p", "title": "P"}],
        "statusBarItems": [{"id": "s"}],
        "events": [{"on": "appearance.changed"}]
    }});
    let f = fixture(json!([]), "1.5", extra, FakeNet::default());
    assert!(
        f.ctx
            .dispatch(
                "statusBar.update",
                &json!({"id": "s", "text": "3 failing", "tone": "danger"})
            )
            .is_ok()
    );
    assert_eq!(
        f.ctx.live.status("s").and_then(|s| s.text).as_deref(),
        Some("3 failing")
    );
    assert!(
        f.ctx
            .dispatch("statusBar.update", &json!({"id": "other", "text": "x"}))
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch("statusBar.update", &json!({"id": "s", "tone": "pink"}))
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch("statusBar.update", &json!({"id": "s", "text": "a\nb"}))
            .is_err()
    );
    let tree = json!({"type": "button", "label": "Go", "command": "go"});
    assert!(
        f.ctx
            .dispatch(
                "ui.render",
                &json!({"kind": "panel", "id": "p", "tree": tree})
            )
            .is_ok()
    );
    assert!(f.ctx.live.tree(false, "p").is_some());
    let bad_cmd = json!({"type": "button", "label": "x", "command": "ghost"});
    assert!(
        f.ctx
            .dispatch(
                "ui.render",
                &json!({"kind": "panel", "id": "p", "tree": bad_cmd})
            )
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch(
                "ui.render",
                &json!({"kind": "panel", "id": "nope", "tree": {"type": "divider"}})
            )
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch(
                "ui.render",
                &json!({"kind": "panel", "id": "p", "tree": {"type": "html"}})
            )
            .is_err()
    );
    assert!(
        f.ctx
            .dispatch(
                "events.subscribe",
                &json!({"events": ["appearance.changed"]})
            )
            .is_ok()
    );
    assert!(f.ctx.wants_event("appearance.changed"));
    assert!(
        f.ctx
            .dispatch(
                "events.subscribe",
                &json!({"events": ["workspace.changed"]})
            )
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn process_run_is_limited_to_listed_programs_without_a_shell() {
    let f = fixture(
        json!([{"kind": "process:spawn", "programs": ["echo", "cat", "sleep"]}]),
        "1.4",
        json!({}),
        FakeNet::default(),
    );
    let out = f.ctx.dispatch(
        "process.run",
        &json!({"program": "echo", "args": ["a b", "$HOME", ";", "rm"]}),
    );
    let Ok(out) = out else { panic!("{out:?}") };
    assert_eq!(
        out["stdout"], "a b $HOME ; rm\n",
        "arguments are passed verbatim, never through a shell"
    );
    assert_eq!(out["status"], 0);
    assert!(denied(&f.ctx.dispatch(
        "process.run",
        &json!({"program": "sh", "args": ["-c", "id"]})
    )));
    assert!(denied(
        &f.ctx.dispatch("process.run", &json!({"program": "./evil"}))
    ));
    let piped = f.ctx.dispatch(
        "process.run",
        &json!({"program": "cat", "stdin": "from stdin"}),
    );
    assert_eq!(piped.map(|v| v["stdout"].clone()), Ok(json!("from stdin")));
    let slow = f.ctx.dispatch(
        "process.run",
        &json!({"program": "sleep", "args": ["30"], "timeoutMs": 200}),
    );
    assert_eq!(slow.map(|v| v["timedOut"].clone()), Ok(json!(true)));
    let env = fixture(
        json!([{"kind": "process:spawn", "programs": ["env"]}]),
        "1.4",
        json!({}),
        FakeNet::default(),
    );
    let listing = env.ctx.dispatch("process.run", &json!({"program": "env"}));
    let text = listing
        .map(|v| v["stdout"].as_str().unwrap_or_default().to_owned())
        .unwrap_or_default();
    assert!(text.contains("LUMEN_PLUGIN_ID=probe"));
    assert!(!text.contains("LUMEN_DATA") && !text.contains("API_KEY"));
}

#[test]
fn host_info_and_method_table_agree() {
    let f = fixture(json!(["storage:own"]), "1.0", json!({}), FakeNet::default());
    let info = f.ctx.dispatch("host.info", &json!({}));
    assert_eq!(
        info.as_ref().map(|v| v["hostApi"].clone()),
        Ok(json!("1.10"))
    );
    assert_eq!(
        info.map(|v| v["granted"].clone()),
        Ok(json!(["storage:own"]))
    );
    let table = method_table();
    assert_eq!(table.len(), 46);
    assert!(table.iter().any(|(name, cap, since)| *name == "net.fetch"
        && *cap == Some("net:fetch")
        && *since == (1, 3)));
    // Every method that names a capability needs a version the capability itself was introduced at.
    for (name, cap, since) in &table {
        if let Some(cap) = cap
            && let Some(kind) = super::caps::CapabilityKind::parse(cap)
        {
            assert!(
                kind.since() <= *since || *name == "shell.openExternal",
                "{name}: capability {cap} is newer than the method"
            );
        }
    }
}
