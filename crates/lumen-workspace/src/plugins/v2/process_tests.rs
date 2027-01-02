//! The stdio protocol and supervision, against the test binary acting as a fake plugin.

use super::fakeplugin::spec;
use super::process::PluginProcess;
use super::testkit::{FakeNet, fixture};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

#[cfg(unix)]
mod unix {
    use super::super::process::{LAST_WORDS, stop_together};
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
    fn a_killed_plugin_has_no_writer_of_its_log_left() {
        let f = fixture(json!([]), "1.0", json!({}), FakeNet::default());
        let ctx = Arc::new(f.ctx);
        let Ok(process) = PluginProcess::start(&spec("noisy", &f.dir, &f.dir), ctx) else {
            panic!("start");
        };
        let started = std::time::Instant::now();
        process.kill();
        // On a loaded machine the wait may run out first; it never ends early with lines left.
        let gave_up = started.elapsed() >= LAST_WORDS;
        let logs = process.logs();
        assert!(
            gave_up || logs.iter().any(|line| line == "stderr: noise 1999"),
            "{:?}",
            logs.last()
        );
    }

    #[test]
    fn a_plugin_that_is_gone_is_not_waited_for_again() {
        let f = fixture(json!([]), "1.0", json!({}), FakeNet::default());
        let ctx = Arc::new(f.ctx);
        let Ok(process) = PluginProcess::start(&spec("echo", &f.dir, &f.dir), ctx) else {
            panic!("start");
        };
        process.kill();
        process.hold_a_pipe_open();
        let started = std::time::Instant::now();
        process.kill();
        assert!(started.elapsed() < Duration::from_millis(250));
    }

    #[test]
    fn plugins_are_stopped_side_by_side() {
        let limit = Duration::from_secs(2);
        let processes: Vec<_> = (0..3)
            .map(|_| fixture(json!([]), "1.0", json!({}), FakeNet::default()))
            .map(|f| {
                let spec = spec("deaf", &f.dir, &f.dir);
                let started = PluginProcess::start(&spec, Arc::new(f.ctx));
                (f.dir, started.unwrap_or_else(|err| panic!("{err}")))
            })
            .collect();
        let started = std::time::Instant::now();
        stop_together(processes.iter().map(|(_, process)| process), limit);
        // One after another they would take the limit three times.
        assert!(started.elapsed() < limit * 2, "{:?}", started.elapsed());
        assert!(processes.iter().all(|(_, process)| !process.is_alive()));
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
}

#[test]
fn a_full_pipe_times_out_instead_of_blocking() {
    struct Stuck(std::sync::mpsc::Receiver<()>);
    impl std::io::Write for Stuck {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let (release, blocked) = std::sync::mpsc::channel();
    let writer = super::process::Writer::start(Stuck(blocked));
    let err = writer.write("hello", Duration::from_millis(50));
    assert_eq!(
        err.map_err(|err| err.kind()),
        Err(std::io::ErrorKind::TimedOut)
    );
    drop(release);
}
