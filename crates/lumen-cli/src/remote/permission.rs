//! What a remote session may choose for the agent: the value stored on this machine, or a stricter
//! one. Only this machine can loosen it.

use lumen_provider::HarnessMode;
use lumen_state::{ApprovalMode, Permission};

/// The reason a remote choice is refused.
pub(super) const LOOSER: &str = "a remote session can only make the permission stricter than the one stored on this machine; change it on the desktop";

/// The permission the command `trimmed` asks for, when `current` is in force. `None` for every
/// other line, and for a value the command itself will reject.
fn requested(trimmed: &str, current: Permission) -> Option<Permission> {
    let mut words = trimmed.split_whitespace();
    match (words.next()?, words.next()?) {
        ("/approvals" | "/approval", value) => {
            ApprovalMode::parse(value).map(|approval| current.with_approval(approval))
        }
        ("/permission" | "/permissions", value) => Permission::parse(value),
        ("/mode", value) => HarnessMode::parse(value).map(|mode| current.with_mode(mode)),
        _ => None,
    }
}

/// Whether `trimmed` would choose more than `stored` allows, or let something run unasked that
/// does not now. `current` is the value in force in this session.
pub(super) fn widens(trimmed: &str, stored: Permission, current: Permission) -> bool {
    // Said to run everything, it is refused even where it would change nothing.
    let mut words = trimmed.split_whitespace();
    let waves_through = matches!(words.next(), Some("/approvals" | "/approval"))
        && words.next().and_then(ApprovalMode::parse) == Some(ApprovalMode::Auto);
    if waves_through {
        return true;
    }
    requested(trimmed, current).is_some_and(|wanted| {
        wanted.within(stored) != wanted || (wanted > Permission::Ask && wanted > current)
    })
}

/// Whether `trimmed` chooses a permission.
pub(super) fn chooses(trimmed: &str) -> bool {
    requested(trimmed, Permission::Ask).is_some()
}

/// The permission of a turn, whose client may name a mode of its own. Without `answers` the
/// client cannot show a card: what would ask is refused, and nothing runs that asks elsewhere.
pub(super) fn of_turn(chosen: Permission, mode: Option<&str>, answers: bool) -> Permission {
    let wanted = mode.and_then(HarnessMode::parse).map_or_else(
        || chosen.with_approval(ApprovalMode::Ask),
        |mode| Permission::from_old(mode, ApprovalMode::Ask),
    );
    let widest = if answers {
        Permission::Full
    } else {
        Permission::Ask
    };
    match wanted.within(chosen).min(widest) {
        // A remote turn is never waved through: what Auto would run, its client is asked about.
        Permission::Auto => Permission::Ask,
        permission => permission,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_choice_is_never_looser_than_the_stored_value() {
        for stored in Permission::ALL {
            for current in Permission::ALL.into_iter().filter(|one| *one <= stored) {
                for wanted in Permission::ALL {
                    let line = format!("/permission {}", wanted.as_str());
                    if !widens(&line, stored, current) {
                        assert!(wanted <= stored, "{stored:?}: {line}");
                    }
                }
                for line in [
                    "/approvals auto",
                    "/approvals ask",
                    "/approval allow",
                    "/mode full",
                    "/mode build",
                ] {
                    let got = requested(line, current).expect("a choice");
                    assert!(
                        widens(line, stored, current) || got <= stored,
                        "{stored:?} {current:?}: {line}"
                    );
                }
            }
        }
        // A stored Plan is not left for Ask, and a stricter value is always free to take.
        assert!(widens(
            "/permission ask",
            Permission::Plan,
            Permission::Plan
        ));
        assert!(!widens(
            "/permission plan",
            Permission::Full,
            Permission::Full
        ));
        assert!(!widens(
            "/approvals deny",
            Permission::Plan,
            Permission::Plan
        ));
        assert!(!widens(
            "/approvals rules",
            Permission::Plan,
            Permission::Plan
        ));
    }

    #[test]
    fn a_turn_runs_under_the_strictest_of_host_client_and_what_can_be_answered() {
        for chosen in Permission::ALL {
            for mode in [None, Some("plan"), Some("build"), Some("full"), Some("?")] {
                for answers in [true, false] {
                    let got = of_turn(chosen, mode, answers);
                    assert!(got <= chosen, "{chosen:?} {mode:?} {answers}");
                    assert_ne!(got, Permission::Auto, "a remote turn asks");
                    if !answers {
                        assert!(got <= Permission::Ask, "{chosen:?} {mode:?}");
                    }
                }
            }
        }
        assert_eq!(
            of_turn(Permission::Full, Some("build"), true),
            Permission::Ask
        );
        assert_eq!(of_turn(Permission::Auto, None, true), Permission::Ask);
        assert_eq!(of_turn(Permission::Full, None, true), Permission::Full);
    }
}
