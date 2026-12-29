//! Planted-secret checks for the programs the editor starts, which may be a repository's own.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Runs `test` of `module` again in a process that holds planted Lumen secrets, standing in for
/// Lumen; true in the process that only waits for it.
pub(crate) fn rerun_with_secrets(module: &str, test: &str) -> bool {
    const PROBE: &str = "LUMEN_ENV_PROBE";
    if lumen_common::proc::login_env::var_os(PROBE).is_some() {
        return false;
    }
    let module = module.split_once("::").map_or("", |(_, module)| module);
    let out = lumen_common::proc::command(std::env::current_exe().expect("test binary"))
        .args([&format!("{module}::{test}"), "--exact"])
        .env(PROBE, "1")
        .env("LUMEN_ASKPASS", "planted")
        .env("LUMEN_REMOTE_PASSWORD", "planted")
        .output()
        .expect("run the test binary");
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && report.contains("1 passed"),
        "{report}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    true
}

/// A program that records its environment in `seen`, wherever it is started.
pub(crate) fn env_dumper(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let script = dir.join("dump.sh");
    let body = format!(
        "#!/bin/sh\nenv > '{0}/seen.tmp' && mv '{0}/seen.tmp' '{0}/seen'\n",
        dir.display()
    );
    std::fs::write(&script, body).expect("write");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    script
}

/// Fails when the child saw a planted secret, or never ran.
pub(crate) fn assert_clean(dir: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let env = loop {
        if let Ok(text) = std::fs::read_to_string(dir.join("seen")) {
            break text;
        }
        assert!(Instant::now() < deadline, "the child never ran");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(env.contains("PATH="), "{env}");
    assert!(
        !env.contains("=planted"),
        "a Lumen secret reached the child"
    );
}
