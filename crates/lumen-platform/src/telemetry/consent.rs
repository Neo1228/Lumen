//! The consent state machine. The stored choice never overrides the environment: `DO_NOT_TRACK`,
//! `LUMEN_TELEMETRY_DISABLED` and any CI marker switch everything off.

use serde::{Deserialize, Serialize};

/// What the user answered. `Unset` until the consent dialog is answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    #[default]
    Unset,
    OptedIn,
    OptedOut,
}

/// Why telemetry is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disabled {
    /// The user was never asked (the default).
    NotAsked,
    /// The user said no.
    UserOptOut,
    /// `DO_NOT_TRACK=1`.
    DoNotTrack,
    /// `LUMEN_TELEMETRY_DISABLED=1`.
    EnvDisabled,
    /// A CI environment.
    Ci,
}

/// The resulting state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effective {
    Enabled,
    Disabled(Disabled),
}

impl Effective {
    /// True when events may be recorded.
    #[must_use]
    pub const fn enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }
}

/// Environment switches, injectable for tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Env {
    pub do_not_track: bool,
    pub disabled: bool,
    pub ci: bool,
}

fn truthy(name: &str) -> bool {
    lumen_common::proc::login_env::var(name).is_ok_and(|value| {
        let value = value.trim().to_ascii_lowercase();
        !value.is_empty() && value != "0" && value != "false"
    })
}

impl Env {
    /// Read the process environment.
    #[must_use]
    pub(crate) fn from_process() -> Self {
        Self {
            do_not_track: truthy("DO_NOT_TRACK"),
            disabled: truthy("LUMEN_TELEMETRY_DISABLED"),
            ci: [
                "CI",
                "GITHUB_ACTIONS",
                "GITLAB_CI",
                "BUILDKITE",
                "TF_BUILD",
                "JENKINS_URL",
            ]
            .iter()
            .any(|name| truthy(name)),
        }
    }
}

/// Combine the stored choice with the environment.
#[must_use]
pub fn effective(choice: Choice, env: Env) -> Effective {
    if env.do_not_track {
        return Effective::Disabled(Disabled::DoNotTrack);
    }
    if env.disabled {
        return Effective::Disabled(Disabled::EnvDisabled);
    }
    if env.ci {
        return Effective::Disabled(Disabled::Ci);
    }
    match choice {
        Choice::Unset => Effective::Disabled(Disabled::NotAsked),
        Choice::OptedOut => Effective::Disabled(Disabled::UserOptOut),
        Choice::OptedIn => Effective::Enabled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_off_and_only_an_explicit_yes_enables() {
        let none = Env::default();
        assert_eq!(
            effective(Choice::default(), none),
            Effective::Disabled(Disabled::NotAsked)
        );
        assert_eq!(
            effective(Choice::OptedOut, none),
            Effective::Disabled(Disabled::UserOptOut)
        );
        assert!(effective(Choice::OptedIn, none).enabled());
    }

    #[test]
    fn the_environment_always_wins() {
        let on = Choice::OptedIn;
        assert_eq!(
            effective(
                on,
                Env {
                    do_not_track: true,
                    ..Env::default()
                }
            ),
            Effective::Disabled(Disabled::DoNotTrack)
        );
        assert_eq!(
            effective(
                on,
                Env {
                    disabled: true,
                    ..Env::default()
                }
            ),
            Effective::Disabled(Disabled::EnvDisabled)
        );
        assert_eq!(
            effective(
                on,
                Env {
                    ci: true,
                    ..Env::default()
                }
            ),
            Effective::Disabled(Disabled::Ci)
        );
    }
}
