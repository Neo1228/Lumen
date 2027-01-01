//! The decode itself, inside the helper.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use crate::wire::{Reply, Task};
use crate::{Document, Error, pdf, svg};

/// Do `task`. A library that panics is a broken document.
pub(crate) fn perform(task: Task, document: &Arc<Document>) -> Result<Reply, Error> {
    catch_unwind(AssertUnwindSafe(|| match task {
        Task::SvgOpen { foreground, side } => svg::open(&document.0, foreground, side),
        Task::SvgDraw {
            foreground,
            width,
            height,
        } => svg::draw(&document.0, foreground, width, height),
        Task::PdfOpen => pdf::read(document),
        Task::PdfPage { page, size } => pdf::draw(document, page, size),
        #[cfg(any(test, feature = "test-support"))]
        Task::Fail(fault, with) => tests_only::fail(fault, with),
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
    use super::{Arc, Document, Error, Reply, Task, perform};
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
        /// Open a file, connect to this port and start a process; the reply says which worked,
        /// and whether the system may dump this process.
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
    pub fn fail_for_tests(fault: Fault, with: u32, cancel: &Cancel) -> Result<String, Error> {
        crate::helper::run(
            Task::Fail(fault, with),
            &Arc::new(Document(Vec::new())),
            cancel,
        )
        .map(|reply| reply.text)
    }

    const TWO_GIB: usize = 2 << 30;

    pub(super) fn fail(fault: Fault, with: u32) -> Result<Reply, Error> {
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
                let port = u16::try_from(with).unwrap_or_default();
                // Before the process: that one may take a while to fail.
                if std::fs::read("/etc/hosts").is_ok() {
                    text.push_str("file ");
                }
                if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    text.push_str("network ");
                }
                let exe = std::env::current_exe().unwrap_or_default();
                if lumen_common::proc::command(exe).spawn().is_ok() {
                    text.push_str("process ");
                }
                if lumen_common::isolate::for_tests::may_be_dumped() {
                    text.push_str("dump");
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
    pub(crate) fn perform_here(task: Task, document: &Arc<Document>) -> Result<Reply, Error> {
        let document = Arc::clone(document);
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || perform(task, &document))
            .map_err(|_unstarted| Error::Unavailable)?
            .join()
            .unwrap_or(Err(Error::Broken))
    }
}
