//! Ctrl+C, `SIGTERM` and `SIGHUP` for a command that drives a run itself: what it started is
//! ended on purpose, as quitting the app does, and the run waits for `recover`.

use std::io::Write as _;
use std::path::Path;
use std::sync::Once;
use std::time::Duration;

use lumen_core::shutdown;

/// The exit status of a command that a signal ended.
pub(super) const INTERRUPTED: i32 = 130;

/// How long the command may take to end by itself before it is ended: one that waits at a
/// question does not see the signal.
const LEAVE: Duration = Duration::from_millis(500);

fn end_started(data_dir: &Path) {
    static ENDED: Once = Once::new();
    // Whoever comes second waits for the first.
    ENDED.call_once(|| {
        lumen_orchestration::quit::begin(data_dir).wait();
        // Not `eprintln!`: after a hangup the terminal is gone, and a failed write would panic
        // here, on the thread that has yet to end the process.
        let _ = writeln!(
            std::io::stderr(),
            "lumen: interrupted; `lumen orchestrate recover --drive` carries the run on"
        );
    });
}

/// From now on a signal ends what this command starts for `data_dir`. Call it before the
/// command drives a run with an engine of its own.
pub(super) fn end_on_signal(data_dir: &Path) {
    static WATCHING: Once = Once::new();
    let data_dir = data_dir.to_path_buf();
    WATCHING.call_once(move || {
        shutdown::install();
        std::thread::spawn(move || {
            while !shutdown::requested() {
                std::thread::sleep(Duration::from_millis(100));
            }
            end_started(&data_dir);
            std::thread::sleep(LEAVE);
            std::process::exit(INTERRUPTED);
        });
    });
}

/// Ask after the engine returned: after a signal, true once what was started is gone. The
/// command then ends with [`INTERRUPTED`], whatever the engine answered.
pub(super) fn interrupted(data_dir: &Path) -> bool {
    let requested = shutdown::requested();
    if requested {
        end_started(data_dir);
    }
    requested
}
