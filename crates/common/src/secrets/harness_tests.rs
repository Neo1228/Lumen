//! A test run must not reach the developer's credential store.

use super::{BACKEND_ENV, SecretStore, under_test_harness};

#[test]
fn harness_open_uses_only_the_file_store() {
    assert!(
        under_test_harness(),
        "a cargo test binary carries a hash suffix"
    );
    if crate::proc::login_env::var(BACKEND_ENV).is_ok_and(|value| value.trim() == "native") {
        return;
    }
    let dir = std::env::temp_dir().join(format!("lumen-harness-{}", std::process::id()));
    assert!(SecretStore::open(&dir).native.is_none());
}
