//! Crash reports: a bounded local store written by the panic hook (with breadcrumbs and a
//! backtrace, all redacted), the text shown in the crash dialog, a prefilled issue link, and an
//! optional upload that only ever goes to an endpoint the user configured.

pub mod breadcrumbs;
pub mod redact;
pub mod signal;
pub mod store;
pub mod upload;

pub use breadcrumbs::{Crumb, crumb, recent};
pub use store::{Report, Status, Store};

use std::borrow::Cow;
use std::path::PathBuf;

/// Build a report from a panic.
#[must_use]
pub fn report_from_panic(info: &std::panic::PanicHookInfo<'_>) -> Report {
    let payload = info.payload();
    let message: Cow<'_, str> = if let Some(text) = payload.downcast_ref::<&str>() {
        Cow::Borrowed(text)
    } else if let Some(text) = payload.downcast_ref::<String>() {
        Cow::Borrowed(text.as_str())
    } else {
        Cow::Borrowed("panic")
    };
    let location = info
        .location()
        .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
        .unwrap_or_default();
    let thread = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_owned();
    let backtrace = std::backtrace::Backtrace::force_capture().to_string();
    Report::new(
        &message,
        &location,
        &thread,
        &backtrace,
        recent(),
        lumen_core::timeutil::now_secs(),
    )
}

/// Chain a panic hook that stores a [`Report`] in `data_dir` (errors are ignored: a panic hook
/// must not panic) and then runs the previous hook. Nothing is sent anywhere.
pub fn install_hook(data_dir: PathBuf) {
    // Record a native crash (fatal signal/abnormal exit) from the previous run before this
    // session starts its own marker.
    signal::recover_previous(&data_dir);
    breadcrumbs::install_store(&data_dir);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = Store::new(&data_dir).add(report_from_panic(info));
        previous(info);
    }));
}
