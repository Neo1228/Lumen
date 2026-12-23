//! The cancel flag of the request whose tool is running on this thread.
//!
//! Tool functions are called through a shared dispatcher that carries no request, so long
//! running tools (shell commands, desktop input) read the flag from here.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

thread_local! {
    static CURRENT: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

struct Restore(Option<Arc<AtomicBool>>);

impl Drop for Restore {
    fn drop(&mut self) {
        CURRENT.set(self.0.take());
    }
}

/// Run `work` with `cancel` visible to the tools it calls.
pub(crate) fn scope<T>(cancel: &Arc<AtomicBool>, work: impl FnOnce() -> T) -> T {
    let _restore = Restore(CURRENT.replace(Some(Arc::clone(cancel))));
    work()
}

/// The flag of the running request, when the caller set one.
pub(crate) fn current() -> Option<Arc<AtomicBool>> {
    CURRENT.with_borrow(Clone::clone)
}
