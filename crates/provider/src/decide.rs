//! What happens to a tool call once the policy has not refused it: the one place that combines
//! the permission mode, a forced question and whether anyone can answer.
//!
//! Denial by the administrator or a gate hook comes first, from `Pipeline::admit`. See
//! `docs/architecture/policy.md`.

use crate::types::HarnessMode;

/// Why a call is refused when nobody can be asked.
pub(crate) const NO_APPROVER: &str = "No approval channel is available for this request";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Run,
    Ask,
    Refuse,
}

/// `explicit`: a person has to see this call (a gate hook, a secret, network access).
/// `settled`: the mode or an earlier answer lets it run without a question.
/// `answerable`: there is an approval hook.
///
/// Without a hook only full access runs anything, and nothing explicit.
pub(crate) fn decide(
    mode: HarnessMode,
    explicit: bool,
    settled: bool,
    answerable: bool,
) -> Decision {
    if !explicit && settled {
        Decision::Run
    } else if answerable {
        Decision::Ask
    } else if !explicit && mode == HarnessMode::Full {
        Decision::Run
    } else {
        Decision::Refuse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_matrix() {
        use Decision::{Ask, Refuse, Run};
        // (explicit, settled, answerable) in binary order, for Plan and Build; then Full.
        let asking = [Refuse, Ask, Run, Run, Refuse, Ask, Refuse, Ask];
        let full = [Run, Ask, Run, Run, Refuse, Ask, Refuse, Ask];
        for (mode, expected) in [
            (HarnessMode::Plan, asking),
            (HarnessMode::Build, asking),
            (HarnessMode::AcceptEdits, asking),
            (HarnessMode::Full, full),
        ] {
            for (bits, want) in expected.into_iter().enumerate() {
                let got = decide(mode, bits & 4 != 0, bits & 2 != 0, bits & 1 != 0);
                assert_eq!(got, want, "{mode:?} {bits:03b}");
            }
        }
    }
}
