//! What the merge row of the pull/merge request page shows and allows: one decision table from
//! the host's merge state, the draft flag, the review decision and the checks summary to the dot
//! colour, the status word, the merge button state and the auto-merge control.

use lumen_integrations::forge::PrDetail;

/// Colour of the status dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeTone {
    Green,
    Yellow,
    Red,
    Gray,
    Purple,
}

/// State of the merge button; the key names the tooltip and status words in the catalog
/// (`forge.pr.merge.tip.<key>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeButton {
    Enabled,
    /// Mergeable, with a caveat the tooltip names.
    Warn(&'static str),
    Disabled(&'static str),
}

/// The auto-merge control beside the merge button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMerge {
    /// Nothing to wait for (already mergeable) or nothing to merge.
    Hidden,
    /// The request cannot merge yet but will once its blockers clear.
    Available,
    /// Armed with this method; pressing disarms.
    Armed(&'static str),
    /// Auto-merge cannot be armed; the key names the tooltip.
    Disabled(&'static str),
}

/// The decision for one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergeDecision {
    pub tone: MergeTone,
    /// Status word key (`forge.pr.merge.status.<key>`).
    pub status: &'static str,
    pub merge: MergeButton,
    pub auto: AutoMerge,
}

/// How a reviewer's state word reads on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewKind {
    Approved,
    ChangesRequested,
    Requested,
    Other,
}

/// Classify a reviewer's state word (`APPROVED`, `CHANGES_REQUESTED`, `REQUESTED`, ...).
pub fn review_kind(state: &str) -> ReviewKind {
    match state {
        "APPROVED" => ReviewKind::Approved,
        "CHANGES_REQUESTED" => ReviewKind::ChangesRequested,
        "REQUESTED" => ReviewKind::Requested,
        _ => ReviewKind::Other,
    }
}

/// Counts of failed and pending checks in a summary such as `3 passed, 1 failed, 2 pending`.
fn check_counts(summary: &str) -> (u32, u32) {
    let (mut failed, mut pending) = (0, 0);
    for part in summary.split(',') {
        let mut words = part.split_whitespace();
        let (Some(count), Some(word)) = (words.next(), words.next()) else {
            continue;
        };
        let Ok(count) = count.parse::<u32>() else {
            continue;
        };
        match word {
            "failed" | "failing" => failed += count,
            "pending" | "running" => pending += count,
            _ => {}
        }
    }
    (failed, pending)
}

fn armed_method(method: &str) -> &'static str {
    match method {
        "squash" => "squash",
        "rebase" => "rebase",
        _ => "merge",
    }
}

/// Decide the merge row of `detail`.
pub fn merge_decision(detail: &PrDetail) -> MergeDecision {
    let state = detail.pr.state.to_ascii_uppercase();
    let mergeable = detail.pr.mergeable.to_ascii_uppercase();
    let mut host = detail.merge_state.to_ascii_uppercase();
    let review = detail.review_decision.to_ascii_uppercase();
    let (failed, pending) = check_counts(&detail.pr.checks);
    let armed = detail
        .auto_merge
        .as_deref()
        .map(|method| AutoMerge::Armed(armed_method(method)));
    let hide = AutoMerge::Hidden;
    let make = |tone, status, merge, auto| MergeDecision {
        tone,
        status,
        merge,
        auto: armed.unwrap_or(auto),
    };
    if state.contains("MERGE") {
        return MergeDecision {
            tone: MergeTone::Purple,
            status: "merged",
            merge: MergeButton::Disabled("merged"),
            auto: hide,
        };
    }
    if state.contains("CLOS") {
        return MergeDecision {
            tone: MergeTone::Red,
            status: "closed",
            merge: MergeButton::Disabled("closed"),
            auto: hide,
        };
    }
    if host.is_empty() {
        // Hosts that report only `mergeable`.
        host = match mergeable.as_str() {
            "MERGEABLE" | "CLEAN" => "CLEAN",
            "CONFLICTING" | "CONFLICT" => "DIRTY",
            _ => "UNKNOWN",
        }
        .to_owned();
    }
    if detail.draft || host == "DRAFT" {
        return make(
            MergeTone::Gray,
            "draft",
            MergeButton::Disabled("draft"),
            AutoMerge::Disabled("draft"),
        );
    }
    if host == "DIRTY" || mergeable == "CONFLICTING" || mergeable == "CONFLICT" {
        return make(
            MergeTone::Red,
            "conflicts",
            MergeButton::Disabled("conflicts"),
            AutoMerge::Disabled("conflicts"),
        );
    }
    match host.as_str() {
        "BEHIND" => make(
            MergeTone::Yellow,
            "behind",
            MergeButton::Disabled("behind"),
            AutoMerge::Disabled("behind"),
        ),
        "BLOCKED" => {
            let (tone, status) = if failed > 0 {
                (MergeTone::Red, "checks_failing")
            } else if review == "CHANGES_REQUESTED" {
                (MergeTone::Red, "changes_requested")
            } else if review == "REVIEW_REQUIRED" {
                (MergeTone::Yellow, "review_required")
            } else if pending > 0 {
                (MergeTone::Yellow, "checks_running")
            } else {
                (MergeTone::Yellow, "blocked")
            };
            let auto = if failed > 0 {
                AutoMerge::Disabled("checks_failing")
            } else {
                AutoMerge::Available
            };
            make(tone, status, MergeButton::Disabled(status), auto)
        }
        "UNSTABLE" => make(
            MergeTone::Yellow,
            "unstable",
            MergeButton::Warn("unstable"),
            hide,
        ),
        "UNKNOWN" => make(
            MergeTone::Gray,
            "checking",
            MergeButton::Disabled("checking"),
            hide,
        ),
        // CLEAN, HAS_HOOKS and anything the host adds that does not block.
        _ => {
            if failed > 0 {
                make(
                    MergeTone::Yellow,
                    "optional_failing",
                    MergeButton::Warn("optional_failing"),
                    hide,
                )
            } else {
                make(MergeTone::Green, "ready", MergeButton::Enabled, hide)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_integrations::forge::PrStatus;

    fn detail(state: &str, host: &str, mergeable: &str, checks: &str) -> PrDetail {
        PrDetail {
            pr: PrStatus {
                number: 1,
                state: state.to_owned(),
                mergeable: mergeable.to_owned(),
                checks: checks.to_owned(),
                ..PrStatus::default()
            },
            merge_state: host.to_owned(),
            ..PrDetail::default()
        }
    }

    #[test]
    fn counts_failed_and_pending_checks() {
        assert_eq!(check_counts("3 passed, 1 failed, 2 pending"), (1, 2));
        assert_eq!(check_counts("none"), (0, 0));
        assert_eq!(check_counts("failing"), (0, 0));
    }

    #[test]
    #[allow(clippy::too_many_lines, reason = "one data table, one case per row")]
    fn the_decision_table() {
        type Case = (
            &'static str,
            PrDetail,
            MergeTone,
            &'static str,
            MergeButton,
            AutoMerge,
        );
        let mut draft = detail("OPEN", "DRAFT", "MERGEABLE", "none");
        draft.draft = true;
        let mut changes = detail("OPEN", "BLOCKED", "MERGEABLE", "2 passed");
        changes.review_decision = "CHANGES_REQUESTED".to_owned();
        let mut review = detail("OPEN", "BLOCKED", "MERGEABLE", "2 passed");
        review.review_decision = "REVIEW_REQUIRED".to_owned();
        let cases: Vec<Case> = vec![
            (
                "clean",
                detail("OPEN", "CLEAN", "MERGEABLE", "4 passed"),
                MergeTone::Green,
                "ready",
                MergeButton::Enabled,
                AutoMerge::Hidden,
            ),
            (
                "mergeable only",
                detail("OPEN", "", "MERGEABLE", "none"),
                MergeTone::Green,
                "ready",
                MergeButton::Enabled,
                AutoMerge::Hidden,
            ),
            (
                "unknown",
                detail("OPEN", "", "UNKNOWN", "none"),
                MergeTone::Gray,
                "checking",
                MergeButton::Disabled("checking"),
                AutoMerge::Hidden,
            ),
            (
                "draft",
                draft,
                MergeTone::Gray,
                "draft",
                MergeButton::Disabled("draft"),
                AutoMerge::Disabled("draft"),
            ),
            (
                "conflicts",
                detail("OPEN", "DIRTY", "CONFLICTING", "1 passed"),
                MergeTone::Red,
                "conflicts",
                MergeButton::Disabled("conflicts"),
                AutoMerge::Disabled("conflicts"),
            ),
            (
                "behind",
                detail("OPEN", "BEHIND", "MERGEABLE", "1 passed"),
                MergeTone::Yellow,
                "behind",
                MergeButton::Disabled("behind"),
                AutoMerge::Disabled("behind"),
            ),
            (
                "blocked by failing checks",
                detail("OPEN", "BLOCKED", "MERGEABLE", "1 passed, 1 failed"),
                MergeTone::Red,
                "checks_failing",
                MergeButton::Disabled("checks_failing"),
                AutoMerge::Disabled("checks_failing"),
            ),
            (
                "blocked by running checks",
                detail("OPEN", "BLOCKED", "MERGEABLE", "1 passed, 2 pending"),
                MergeTone::Yellow,
                "checks_running",
                MergeButton::Disabled("checks_running"),
                AutoMerge::Available,
            ),
            (
                "changes requested",
                changes,
                MergeTone::Red,
                "changes_requested",
                MergeButton::Disabled("changes_requested"),
                AutoMerge::Available,
            ),
            (
                "review required",
                review,
                MergeTone::Yellow,
                "review_required",
                MergeButton::Disabled("review_required"),
                AutoMerge::Available,
            ),
            (
                "blocked, no reason",
                detail("OPEN", "BLOCKED", "MERGEABLE", "none"),
                MergeTone::Yellow,
                "blocked",
                MergeButton::Disabled("blocked"),
                AutoMerge::Available,
            ),
            (
                "unstable",
                detail("OPEN", "UNSTABLE", "MERGEABLE", "3 passed, 1 failed"),
                MergeTone::Yellow,
                "unstable",
                MergeButton::Warn("unstable"),
                AutoMerge::Hidden,
            ),
            (
                "clean with an optional failure",
                detail("OPEN", "CLEAN", "MERGEABLE", "3 passed, 1 failed"),
                MergeTone::Yellow,
                "optional_failing",
                MergeButton::Warn("optional_failing"),
                AutoMerge::Hidden,
            ),
            (
                "merged",
                detail("MERGED", "CLEAN", "MERGEABLE", "1 passed"),
                MergeTone::Purple,
                "merged",
                MergeButton::Disabled("merged"),
                AutoMerge::Hidden,
            ),
            (
                "closed",
                detail("CLOSED", "CLEAN", "MERGEABLE", "1 passed"),
                MergeTone::Red,
                "closed",
                MergeButton::Disabled("closed"),
                AutoMerge::Hidden,
            ),
        ];
        for (name, input, tone, status, merge, auto) in cases {
            let got = merge_decision(&input);
            assert_eq!(got.tone, tone, "{name}: tone");
            assert_eq!(got.status, status, "{name}: status");
            assert_eq!(got.merge, merge, "{name}: merge button");
            assert_eq!(got.auto, auto, "{name}: auto-merge");
        }
    }

    #[test]
    fn an_armed_auto_merge_stays_visible_until_the_request_ends() {
        let mut blocked = detail("OPEN", "BLOCKED", "MERGEABLE", "1 pending");
        blocked.auto_merge = Some("squash".to_owned());
        assert_eq!(merge_decision(&blocked).auto, AutoMerge::Armed("squash"));
        let mut merged = detail("MERGED", "CLEAN", "MERGEABLE", "1 passed");
        merged.auto_merge = Some("merge".to_owned());
        assert_eq!(merge_decision(&merged).auto, AutoMerge::Hidden);
    }
}
