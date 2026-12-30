//! The panic hook stores a redacted report with breadcrumbs and a backtrace. Own test binary so
//! the process-global hook affects nothing else.

use lumen_platform::crash::{self, Status, Store};

#[test]
fn a_panic_in_a_thread_leaves_a_pending_report() {
    let data = lumen_common::testutil::temp_dir("panic-hook");
    crash::crumb("test", "opened the thing");
    crash::install_hook(data.to_path_buf());
    let handle = std::thread::Builder::new()
        .name("worker-x".to_owned())
        .spawn(|| {
            let secret = "api_key=abcdefghijklmnop0123";
            std::panic::panic_any(format!("exploded near {secret}"));
        })
        .expect("spawn");
    assert!(handle.join().is_err());
    let report = Store::new(&data).latest_pending().expect("report stored");
    assert_eq!(report.thread, "worker-x");
    assert_eq!(report.status, Status::Pending);
    assert!(report.message.contains("exploded"));
    assert!(!report.message.contains("abcdefghijklmnop0123"));
    assert!(
        report
            .breadcrumbs
            .iter()
            .any(|c| c.message == "opened the thing")
    );
    assert!(!report.backtrace.is_empty());
}
