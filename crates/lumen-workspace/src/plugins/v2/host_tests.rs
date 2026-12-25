//! Host API behaviour: grants, denials, scopes, limits, audit.

use super::audit::AuditEntry;
use super::host::{HostError, code};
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

#[cfg(unix)]
#[test]
fn git_stays_closed_under_other_spellings_and_links() {
    let f = fixture(
        json!([{"kind": "fs:write", "roots": ["workspace"]}]),
        "1.2",
        json!({}),
        FakeNet::default(),
    );
    let work = f.dir.join("work");
    assert!(fs::create_dir_all(work.join(".git/hooks")).is_ok());
    assert!(std::os::unix::fs::symlink(".git/hooks", work.join("tools")).is_ok());
    for path in [".GIT/hooks/pre-commit", ".git./config", "tools/pre-commit"] {
        assert!(
            denied(&f.ctx.dispatch(
                "fs.write",
                &json!({"root": "workspace", "path": path, "text": "x"})
            )),
            "{path}"
        );
    }
    assert!(!work.join(".git/hooks/pre-commit").exists());
}
