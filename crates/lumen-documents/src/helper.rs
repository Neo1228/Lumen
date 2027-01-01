//! The helper process: starting one for a decode, answering it, and being one.

use std::io::{self, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::{ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lumen_common::isolate::{Ending, Isolated, Limits, WATCH_EVERY, Watched, run_limited};

use crate::wire::{self, Ask, Message, Reply, Task};
use crate::{Document, Error, fonts, work};

/// Seconds one decode may take.
pub const TIME_LIMIT_SECONDS: u32 = 15;
/// Memory one decode may use, on top of the program itself.
pub const MEMORY_LIMIT_MIB: u32 = 1024;
/// Helpers that run at once, so at most twice [`MEMORY_LIMIT_MIB`] is in use. Others wait.
const MAX_RUNNING: usize = 2;
/// Bytes of faces that one document may have the app send. A helper asks for each face once.
const MAX_FONT_BYTES: usize = 512 * 1024 * 1024;

const LIMITS: Limits = Limits {
    memory: MEMORY_LIMIT_MIB as u64 * 1024 * 1024,
    time: Duration::from_secs(TIME_LIMIT_SECONDS as u64),
};
const FLAG: &str = "__lumen-decode";
/// How long a helper that is at its end may take to end.
const SETTLE: Duration = Duration::from_secs(2);

/// Gives up a decode from another thread: its helper is ended at once.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// How many helpers run.
struct Running(usize);

/// One of the [`MAX_RUNNING`] places, free again when dropped.
struct Place;

static RUNNING: Mutex<Running> = Mutex::new(Running(0));
static FREED: Condvar = Condvar::new();

impl Place {
    /// Helpers that do not go although they were ended keep their places, so this has an end too.
    fn wait(cancel: &Cancel) -> Result<Self, Error> {
        let give_up = Instant::now() + LIMITS.time;
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if running.0 < MAX_RUNNING {
                running.0 += 1;
                return Ok(Self);
            }
            if Instant::now() >= give_up {
                return Err(Error::Unavailable);
            }
            running = FREED
                .wait_timeout(running, WATCH_EVERY)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        RUNNING.lock().unwrap_or_else(PoisonError::into_inner).0 -= 1;
        FREED.notify_one();
    }
}

/// Have a helper do `task`. Returns when it has answered, was ended at the deadline, or
/// `cancel` was used; the helper is ended by then.
pub(crate) fn run(task: Task, document: &Arc<Document>, cancel: &Cancel) -> Result<Reply, Error> {
    if document.0.len() > wire::MAX_INPUT {
        return Err(Error::TooLarge);
    }
    let place = Place::wait(cancel)?;
    #[cfg(any(test, feature = "test-support"))]
    if program().is_none() {
        let _place = place;
        return work::perform_here(task, document);
    }
    let program = program().ok_or(Error::Unavailable)?;
    let mut helper =
        Isolated::start(&program, FLAG, LIMITS, place).map_err(|_unstarted| Error::Unavailable)?;
    #[cfg(any(test, feature = "test-support"))]
    LAST.store(helper.id(), Ordering::Relaxed);
    let deadline = Instant::now() + LIMITS.time;
    let (input, output) = helper.take_pipes().ok_or(Error::Unavailable)?;
    let (say, said) = sync_channel(1);
    let document = Arc::clone(document);
    let ready = Arc::new(AtomicBool::new(false));
    let set_ready = Arc::clone(&ready);
    std::thread::Builder::new()
        .name("lumen-document".into())
        .spawn(move || {
            // Nobody listens when the decode was given up.
            let _ = say.send(converse(input, output, &set_ready, task, &document.0));
        })
        .map_err(|_unstarted| Error::Unavailable)?;
    match attend(&mut helper, &said, deadline, cancel) {
        // Dropping the helper ends it.
        Some(answer) => answer,
        // It never got to the document: a library is missing, or the sandbox refused it.
        None if !ready.load(Ordering::Relaxed) => Err(Error::Unavailable),
        None => Err(match helper.end() {
            Ending::Memory => Error::Memory,
            Ending::Time => Error::Timeout,
            Ending::Stack => Error::TooDeep,
            Ending::Done | Ending::Failed => Error::Crashed,
        }),
    }
}

/// Wait for the answer. `None` when the helper ended without one, or has to be ended for its
/// memory.
fn attend(
    helper: &mut Isolated,
    said: &Receiver<io::Result<Result<Reply, Error>>>,
    deadline: Instant,
    cancel: &Cancel,
) -> Option<Result<Reply, Error>> {
    loop {
        match next(said) {
            Ok(Ok(answer)) => return Some(answer),
            // The pipe broke or the helper talks nonsense.
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                let end = Instant::now() + SETTLE;
                while helper.watch() == Watched::Runs && Instant::now() < end {
                    std::thread::sleep(WATCH_EVERY);
                }
                return None;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.is_cancelled() {
            return Some(Err(Error::Cancelled));
        }
        if Instant::now() >= deadline {
            return Some(Err(Error::Timeout));
        }
        match helper.watch() {
            Watched::Runs => {}
            // Its answer can still be on the way.
            Watched::Ended => return said.recv_timeout(SETTLE).ok()?.ok(),
            Watched::OverMemory => return None,
        }
    }
}

/// Wait for what comes until the helper is to be looked at again.
///
/// On Windows a wait with a time limit ends with the system's clock: 1 ms took 11 ms there. A
/// sleep of the standard library has a timer of high resolution and took 1.5 ms.
fn next<T>(said: &Receiver<T>) -> Result<T, RecvTimeoutError> {
    if cfg!(windows) {
        std::thread::sleep(WATCH_EVERY);
        said.recv_timeout(Duration::ZERO)
    } else {
        said.recv_timeout(WATCH_EVERY)
    }
}

/// The app's side of the pipes: hand over the task, answer questions about fonts, take the
/// answer.
fn converse(
    input: ChildStdin,
    output: ChildStdout,
    ready: &AtomicBool,
    task: Task,
    document: &[u8],
) -> io::Result<Result<Reply, Error>> {
    let (mut input, mut output) = (BufWriter::new(input), BufReader::new(output));
    if !matches!(
        wire::take_message(&mut output, task.most())?,
        Message::Ready
    ) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    ready.store(true, Ordering::Relaxed);
    wire::put_task(&mut input, task, document)?;
    let mut font_bytes = 0;
    loop {
        let ask = match wire::take_message(&mut output, task.most())? {
            Message::Done(answer) => return Ok(answer),
            Message::Font(ask) => ask,
            Message::Ready => return Err(io::ErrorKind::InvalidData.into()),
        };
        #[cfg(any(test, feature = "test-support"))]
        QUESTIONS.fetch_add(1, Ordering::Relaxed);
        let Ask::Load { face } = ask else {
            wire::put_face(&mut input, fonts::find(&ask))?;
            continue;
        };
        let sent = fonts::lend(face, |bytes, index| {
            font_bytes += bytes.len();
            if font_bytes > MAX_FONT_BYTES {
                return Ok(false);
            }
            wire::put_font(&mut input, Some((bytes, index))).map(|()| true)
        });
        let Some(sent) = sent else {
            wire::put_font(&mut input, None)?;
            continue;
        };
        if !sent? {
            return Ok(Err(Error::TooLarge));
        }
    }
}

/// The program to start: this one, from where no agent can write.
fn program() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(stand_in) = STAND_IN.get() {
        return Some(stand_in.clone());
    }
    lumen_common::proc::own_program()
}

#[cfg(any(test, feature = "test-support"))]
static STAND_IN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
#[cfg(any(test, feature = "test-support"))]
static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(any(test, feature = "test-support"))]
static QUESTIONS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// How often helpers of this process asked about fonts.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn font_questions() -> u32 {
    QUESTIONS.load(Ordering::Relaxed)
}

/// Start this program as the helper. Without one, tests decode in their own process.
#[cfg(any(test, feature = "test-support"))]
pub fn use_helper_for_tests(program: PathBuf) {
    let _ = STAND_IN.set(program);
}

/// The process id of the helper that was started last; 0 before the first.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn helper_id() -> u32 {
    LAST.load(Ordering::Relaxed)
}

/// Set in a helper process, where fonts come over the pipe.
static IS_HELPER: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_helper() -> bool {
    IS_HELPER.load(Ordering::Relaxed)
}

/// Call first in `main`. `Some` is the exit code of a process that was started to decode one
/// document: exit with it and do nothing else.
#[must_use]
pub fn helper_main() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != FLAG {
        return None;
    }
    let args = args.filter_map(|arg| arg.into_string().ok());
    let Some(limits) = Limits::from_arguments(args) else {
        return Some(2);
    };
    IS_HELPER.store(true, Ordering::Relaxed);
    Some(run_limited(limits, || {
        // Without the app at the other end there is nobody to tell.
        let _ = serve();
    }))
}

fn serve() -> io::Result<()> {
    say(&Message::Ready)?;
    let (task, document) = wire::take_task(&mut io::stdin().lock())?;
    let answer = work::perform(task, &Arc::new(Document(document)));
    say(&Message::Done(answer))
}

fn say(message: &Message) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    wire::put_message(&mut out, message)?;
    out.flush()
}

/// Ask the app which face answers `ask`.
pub(crate) fn ask_face(ask: &Ask) -> Option<u64> {
    say(&Message::Font(ask.clone())).ok()?;
    wire::take_face(&mut io::stdin().lock()).ok()?
}

/// Ask the app for the bytes of a face.
pub(crate) fn ask_font(face: u64) -> Option<(Vec<u8>, u32)> {
    say(&Message::Font(Ask::Load { face })).ok()?;
    wire::take_font(&mut io::stdin().lock()).ok()?
}
