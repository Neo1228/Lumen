//! The decode itself, inside the helper.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use crate::wire::{Reply, Task};
use crate::{Error, pdf, svg};

/// Do `task`. A library that panics is a broken document.
pub(crate) fn perform(task: Task, document: &Arc<[u8]>) -> Result<Reply, Error> {
    catch_unwind(AssertUnwindSafe(|| match task {
        Task::SvgOpen { foreground, side } => svg::open(document, foreground, side),
        Task::SvgDraw {
            foreground,
            width,
            height,
        } => svg::draw(document, foreground, width, height),
        Task::PdfOpen => pdf::read(document),
        Task::PdfPage { page, dpi } => pdf::draw(document, page, dpi),
        #[cfg(any(test, feature = "test-support"))]
        Task::Fail(fault) => tests_only::fail(fault),
    }))
    .unwrap_or(Err(Error::Broken))
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) use tests_only::perform_here;
#[cfg(any(test, feature = "test-support"))]
pub use tests_only::{Fault, fail_for_tests};

/// Ways to fail that a test picks, and the decode without a helper: a test program does not
/// start itself as one.
#[cfg(any(test, feature = "test-support"))]
mod tests_only {
    use super::{Arc, Error, Reply, Task, perform};
    use crate::Cancel;

    /// What a hostile document could make a library do.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Fault {
        /// One allocation of 2 GiB.
        LargeMemory = 1,
        /// 2 GiB in pieces of 1 KiB.
        SmallMemory,
        Recursion,
        Endless,
        Panic,
        /// Open a file, a socket and a process; the reply says which worked.
        Reach,
    }

    impl Fault {
        pub(crate) const ALL: [Self; 6] = [
            Self::LargeMemory,
            Self::SmallMemory,
            Self::Recursion,
            Self::Endless,
            Self::Panic,
            Self::Reach,
        ];
    }

    /// Have a helper fail with `fault`. The text is what [`Fault::Reach`] could reach.
    ///
    /// # Errors
    /// What the viewer would show.
    pub fn fail_for_tests(fault: Fault, cancel: &Cancel) -> Result<String, Error> {
        crate::helper::run(Task::Fail(fault), &Arc::from([0_u8; 0]), cancel).map(|reply| reply.text)
    }

    const TWO_GIB: usize = 2 << 30;

    pub(super) fn fail(fault: Fault) -> Result<Reply, Error> {
        let mut text = String::new();
        match fault {
            Fault::LargeMemory => {
                std::hint::black_box(vec![1_u8; TWO_GIB]);
            }
            Fault::SmallMemory => {
                let kept: Vec<Box<[u8; 1024]>> =
                    (0..TWO_GIB / 1024).map(|_| Box::new([1; 1024])).collect();
                std::hint::black_box(kept);
            }
            Fault::Recursion => {
                std::hint::black_box(recurse(u64::MAX));
            }
            Fault::Endless => loop {
                std::hint::spin_loop();
            },
            #[expect(clippy::panic, reason = "what this stands for")]
            Fault::Panic => panic!("the document says: secret words"),
            Fault::Reach => {
                let exe = std::env::current_exe().unwrap_or_default();
                if std::fs::File::open(&exe).is_ok() || std::fs::File::open("/etc/hosts").is_ok() {
                    text.push_str("file ");
                }
                if std::net::UdpSocket::bind("127.0.0.1:0").is_ok() {
                    text.push_str("network ");
                }
                if lumen_common::proc::command(exe).spawn().is_ok() {
                    text.push_str("process");
                }
            }
        }
        Ok(Reply {
            text,
            ..Reply::default()
        })
    }

    #[expect(unconditional_recursion, reason = "it is to end the stack")]
    fn recurse(depth: u64) -> u64 {
        let frame = std::hint::black_box([depth; 64]);
        recurse(depth - 1).wrapping_add(frame[1])
    }

    /// Without a helper, on a thread with the helper's stack.
    pub(crate) fn perform_here(task: Task, document: &Arc<[u8]>) -> Result<Reply, Error> {
        let document = Arc::clone(document);
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || perform(task, &document))
            .map_err(|_unstarted| Error::Unavailable)?
            .join()
            .unwrap_or(Err(Error::Broken))
    }
}
