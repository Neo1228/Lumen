//! Test-only temp directory guard shared by the crate's unit tests.

use std::ops::Deref;
use std::path::Path;

/// A directory under the system temp dir, removed when the guard drops (also when a test panics).
pub(crate) struct TestDir(lumen_common::testutil::TestDir);

impl TestDir {
    /// Fresh empty directory named after `label`, the pid and a counter.
    pub(crate) fn new(label: &str) -> Result<Self, String> {
        Ok(Self(lumen_common::testutil::TestDir::with_prefix(
            "lumen-companion",
            label,
        )))
    }
}

impl Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}
