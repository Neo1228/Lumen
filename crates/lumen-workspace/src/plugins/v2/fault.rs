//! Why a plugin that judges tool calls is not there to answer. Every reason refuses the call,
//! whatever the plugin's `onError` says. `onError` decides about an answer that is none, which is
//! no [`Fault`]: see [`Answered`].

use std::process::ExitStatus;

use serde_json::Value;

/// What a plugin answered in time.
#[derive(Debug)]
pub(crate) struct Answered {
    /// The error is the one it answered with.
    pub(crate) value: Result<Value, String>,
    /// A host call failed meanwhile. An agent can use up the limits of the host API, so an answer
    /// that is none may be no fault of the plugin.
    pub(crate) host_failed: bool,
}

/// Why a question got no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// It let the time pass, or stopped reading and was ended by Lumen for it.
    Late,
    /// The files or the plugin itself are not what the user allowed, or cannot be checked.
    Changed,
    /// The copy it ran from was changed.
    Copy,
    /// Its process ended, with whatever exit code. What it was told may have made it do so.
    Exited,
    /// A signal ended it.
    Ended,
    /// Its program, or what runs it, is not there.
    NoProgram,
    /// It sent more than fits into a message.
    TooLarge,
    /// It sent a message that is not valid JSON.
    Garbled,
    /// Anything else.
    Unknown,
}

/// Why a request has no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Silence {
    /// The plugin answered with an error.
    Answered,
    /// The time ran out or the caller gave up.
    Timeout,
    /// The process cannot be reached any more.
    Gone,
    /// It sent more than fits into a message, so nobody can tell what it answered.
    TooLarge,
    /// It sent a message that is not valid JSON, which may have been the answer.
    Garbled,
}

/// How the process of a plugin came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// With an exit code of its own or of what launched it.
    Itself,
    /// Lumen ended it.
    Host,
    /// By a signal, or with the exit code a launcher makes of one.
    Signal,
    /// With the exit code that says there was nothing to run.
    NoProgram,
    /// It still runs, or nobody can tell.
    Unknown,
}

impl End {
    pub(super) fn of(status: ExitStatus) -> Self {
        match status.code() {
            Some(126 | 127) => Self::NoProgram,
            Some(0..=125) => Self::Itself,
            _ => Self::Signal,
        }
    }
}

impl Fault {
    pub(super) fn of(silence: Silence, end: End) -> Self {
        match (silence, end) {
            (Silence::TooLarge, _) => Self::TooLarge,
            (Silence::Garbled, _) => Self::Garbled,
            (Silence::Timeout, _) | (_, End::Host) => Self::Late,
            (Silence::Gone, End::Itself) => Self::Exited,
            (_, End::Signal) => Self::Ended,
            (_, End::NoProgram) => Self::NoProgram,
            _ => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_told_apart() {
        assert_eq!(Fault::of(Silence::Timeout, End::Itself), Fault::Late);
        assert_eq!(Fault::of(Silence::Gone, End::Host), Fault::Late);
        assert_eq!(Fault::of(Silence::Gone, End::Itself), Fault::Exited);
        assert_eq!(Fault::of(Silence::Gone, End::Signal), Fault::Ended);
        assert_eq!(Fault::of(Silence::TooLarge, End::Unknown), Fault::TooLarge);
        assert_eq!(Fault::of(Silence::Gone, End::Unknown), Fault::Unknown);
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_and_what_a_launcher_makes_of_it_are_told_from_an_exit() {
        use std::os::unix::process::ExitStatusExt as _;
        for signal in 1..32 {
            assert_eq!(End::of(ExitStatus::from_raw(signal)), End::Signal);
            let code = ExitStatus::from_raw((128 + signal) << 8);
            assert_eq!(End::of(code), End::Signal);
        }
        for (code, end) in [
            (0, End::Itself),
            (125, End::Itself),
            (126, End::NoProgram),
            (127, End::NoProgram),
            (128, End::Signal),
            (255, End::Signal),
        ] {
            assert_eq!(End::of(ExitStatus::from_raw(code << 8)), end, "{code}");
        }
    }
}
