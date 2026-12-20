//! The stdio protocol and supervision, against the test binary acting as a fake plugin.

use super::fakeplugin::spec;
use super::process::PluginProcess;
use super::testkit::{FakeNet, fixture};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

#[cfg(unix)]
mod unix {
    use super::*;

    #[test]
    fn handshake_requests_and_host_calls_work() {
        let f = fixture(
            json!(["storage:own"]),
            "1.0",
            json!({"contributes": {"commands": [{"id": "store", "title": "Store"}]}}),
            FakeNet::default(),
        );
        let ctx = Arc::new(f.ctx);
        let process = PluginProcess::start(&spec("echo", &f.dir, &f.dir), Arc::clone(&ctx));
        let Ok(process) = process else {
            panic!("{:?}", process.err())
        };
        assert!(process.is_alive());
        let echoed = process.request(
            "commands/run",
            &json!({"command": "other", "args": [1]}),
            Duration::from_secs(5),
        );
        assert_eq!(echoed.map(|v| v["echo"].clone()), Ok(json!([1])));
        // The plugin calls the host while handling a request: storage.set is granted and lands.
        let stored = process.request(
            "commands/run",
            &json!({"command": "store", "args": {"n": 7}}),
            Duration::from_secs(5),
        );
        assert_eq!(stored.map(|v| v["stored"].clone()), Ok(json!(true)));
        assert_eq!(ctx.store.storage_get("last"), Ok(Some(json!({"n": 7}))));
        let logs = process.logs();
        assert!(
            logs.iter()
                .any(|line| line.contains("stderr: fake plugin started")),
            "{logs:?}"
        );
        assert!(
            logs.iter().any(|line| line.contains("log: initialized")),
            "{logs:?}"
        );
        process.stop();
        assert!(!process.is_alive());
    }

    #[test]
    fn a_denied_host_call_comes_back_as_an_error_code() {
        let f = fixture(json!(["storage:own"]), "1.2", json!({}), FakeNet::default());
        let ctx = Arc::new(f.ctx);
        let Ok(process) = PluginProcess::start(&spec("echo", &f.dir, &f.dir), Arc::clone(&ctx))
        else {
            panic!("start");
        };
        let result = process.request(
            "commands/run",
            &json!({"command": "forbidden"}),
            Duration::from_secs(5),
        );
        assert_eq!(
            result.map(|v| v["code"].clone()),
            Ok(json!(super::super::host::code::DENIED))
        );
        let denied = f.dir.join("data").join("plugins").join("audit.log.jsonl");
        let log = std::fs::read_to_string(denied).unwrap_or_default();
        assert!(
            log.contains("\"fs.read\"") && log.contains("denied"),
            "{log}"
        );
        process.stop();
    }

    #[test]
    fn a_plugin_that_never_initializes_is_killed_and_reported() {
        let f = fixture(json!([]), "1.0", json!({}), FakeNet::default());
        let mut silent = spec("silent", &f.dir, &f.dir);
        silent.init_timeout = Duration::from_millis(400);
        let result = PluginProcess::start(&silent, Arc::new(f.ctx));
        assert!(
            result
                .err()
                .is_some_and(|err| err.contains("did not initialize"))
        );
    }

    #[test]
    fn a_crashing_plugin_fails_pending_requests_and_is_not_alive() {
        let f = fixture(json!([]), "1.0", json!({}), FakeNet::default());
        let ctx = Arc::new(f.ctx);
        let started =
            PluginProcess::start(&spec("crash-after-init", &f.dir, &f.dir), Arc::clone(&ctx));
        let Ok(process) = started else {
            panic!("{:?}", started.err())
        };
        let result = process.request(
            "commands/run",
            &json!({"command": "x"}),
            Duration::from_secs(5),
        );
        assert!(result.is_err());
        std::thread::sleep(Duration::from_millis(200));
        assert!(!process.is_alive());
        let result = process.request(
            "commands/run",
            &json!({"command": "x"}),
            Duration::from_secs(1),
        );
        assert!(
            result
                .err()
                .is_some_and(|err| err.message.contains("exited"))
        );
    }

    #[test]
    fn spawn_failure_is_an_error_not_a_panic() {
        let f = fixture(json!([]), "1.0", json!({}), FakeNet::default());
        let mut bad = spec("echo", &f.dir, &f.dir);
        bad.program = f.dir.join("does-not-exist");
        assert!(PluginProcess::start(&bad, Arc::new(f.ctx)).is_err());
    }
}
