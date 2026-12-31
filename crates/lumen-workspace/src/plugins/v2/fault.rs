//! Why a plugin that judges tool calls gave no usable answer.
//!
//! Every reason refuses the call, except the two of [`Own`]. Three reviews in a row found one more
//! way for an agent to make a plugin fail that was filed as the plugin's own, so that list is
//! closed: a new reason belongs into [`Fault`].

use std::process::ExitStatus;

/// The failures that are the plugin's own, for which its `onError` counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    /// It answered in time, with something that is no answer.
    BadAnswer,
    /// Its process ended by itself, with an exit code a program chooses.
    Exited,
}

/// Why a question got no usable answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Own(Own),
    /// It let the time pass, or stopped reading and was ended by Lumen for it.
    Late,
    /// The files or the plugin itself are not what the user allowed, or cannot be checked.
    Changed,
    /// The copy it ran from was changed.
    Copy,
    /// A signal ended it.
    Ended,
    /// Its program, or what runs it, is not there.
    NoProgram,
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
}

/// How the process of a plugin came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// With an exit code a program chooses.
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
            (Silence::Answered, _) => Self::Own(Own::BadAnswer),
            (Silence::Timeout, _) | (_, End::Host) => Self::Late,
            (Silence::Gone, End::Itself) => Self::Own(Own::Exited),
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
    fn only_a_bad_answer_and_an_exit_of_its_own_are_the_plugins() {
        let ends = [
            End::Itself,
            End::Host,
            End::Signal,
            End::NoProgram,
            End::Unknown,
        ];
        for end in ends {
            let answered = Fault::of(Silence::Answered, end);
            assert_eq!(answered, Fault::Own(Own::BadAnswer));
            assert_eq!(Fault::of(Silence::Timeout, end), Fault::Late);
            let own = matches!(Fault::of(Silence::Gone, end), Fault::Own(_));
            assert_eq!(own, end == End::Itself, "{end:?}");
        }
        assert_eq!(Fault::of(Silence::Gone, End::Host), Fault::Late);
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_and_what_a_launcher_makes_of_it_are_no_exit_of_its_own() {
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
