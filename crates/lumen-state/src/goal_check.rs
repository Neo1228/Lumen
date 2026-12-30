//! The goal engine behind the composer's goal banner: progress of the standing objective (status,
//! working time, number of goal checks, the last check) and the check run after every turn.
//!
//! While a goal is active its text rides on each request's system prompt together with the check
//! protocol: the agent ends each reply with one `Goal check: met - <why>` or
//! `Goal check: continue - <what is left>` line. When a turn ends, the engine reads that line
//! from the reply, counts the check, keeps its text as the last check, and marks the goal met
//! when the agent says so. Time accrues only while a turn runs.

use std::time::{Duration, Instant};

use crate::State;

/// Where a goal stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GoalStatus {
    /// Riding on requests; pursued while a turn runs.
    #[default]
    Active,
    /// Kept but not sent with requests until resumed.
    Paused,
    /// The agent reported it met.
    Met,
}

/// Progress of the standing goal.
#[derive(Clone, Debug, Default)]
pub(crate) struct GoalProgress {
    pub(crate) status: GoalStatus,
    /// Working time already counted.
    accrued: Duration,
    /// Last tick while a turn ran, for the time still being counted.
    last_tick: Option<Instant>,
    /// Goal checks recorded so far.
    pub(crate) checks: u32,
    /// Text of the latest check.
    pub(crate) last_check: Option<String>,
    /// The banner shows the full goal and the last check.
    pub(crate) expanded: bool,
    /// The command that decides the goal, from `/goal --check`.
    pub(crate) check: Option<crate::goal_loop::CheckLoop>,
}

/// The line the agent ends a reply with when a goal is active.
pub(crate) const GOAL_CHECK_PROMPT: &str = " End every reply with exactly one line, `Goal check: met - <why>` when the goal is fully achieved, or `Goal check: continue - <what is left>` when it is not.";

/// Longest last check kept, in characters.
const CHECK_CHARS: usize = 600;

/// The check line of `reply`: the text after the last `Goal check:` label, markdown marks dropped.
#[must_use]
pub(crate) fn parse_goal_check(reply: &str) -> Option<(bool, String)> {
    for line in reply.lines().rev() {
        let plain = line
            .trim()
            .trim_matches(|c| c == '*' || c == '_' || c == '`' || c == '>');
        let plain = plain.trim();
        let lower = plain.to_lowercase();
        let Some(rest) = lower.strip_prefix("goal check:") else {
            continue;
        };
        let offset = plain.len() - rest.len();
        let text = plain
            .get(offset..)
            .unwrap_or(rest)
            .trim()
            .trim_matches(|c| c == '*' || c == '_')
            .trim();
        let met = rest
            .trim_start_matches(|c: char| c == '*' || c == '_' || c.is_whitespace())
            .starts_with("met");
        return Some((
            met,
            lumen_core::textutil::head(text, CHECK_CHARS).to_owned(),
        ));
    }
    None
}

impl State {
    /// Status of the standing goal, when one is set.
    #[must_use]
    pub fn goal_status(&self) -> Option<GoalStatus> {
        self.goal()
            .map(|_| self.transcript.chat_extras.goal_progress.status)
    }

    /// The goal that rides on requests: set and not paused or met.
    #[must_use]
    pub(crate) fn goal_for_prompt(&self) -> Option<&str> {
        self.goal()
            .filter(|_| self.transcript.chat_extras.goal_progress.status == GoalStatus::Active)
    }

    /// Seconds a turn has worked on the goal.
    #[must_use]
    pub fn goal_elapsed_secs(&self) -> u64 {
        let progress = &self.transcript.chat_extras.goal_progress;
        let running = progress
            .last_tick
            .map_or(Duration::ZERO, |at| self.store.clock.since(at));
        (progress.accrued + running).as_secs()
    }

    /// Goal checks recorded.
    #[must_use]
    pub fn goal_checks(&self) -> u32 {
        self.transcript.chat_extras.goal_progress.checks
    }

    /// Text of the last goal check.
    #[must_use]
    pub fn goal_last_check(&self) -> Option<&str> {
        self.transcript
            .chat_extras
            .goal_progress
            .last_check
            .as_deref()
    }

    /// Whether the banner shows the full goal.
    #[must_use]
    pub fn goal_expanded(&self) -> bool {
        self.transcript.chat_extras.goal_progress.expanded
    }

    /// A turn is running with the goal active (the banner says "Pursuing").
    #[must_use]
    pub fn goal_pursuing(&self) -> bool {
        self.goal_for_prompt().is_some() && self.busy()
    }

    pub fn toggle_goal_expanded(&mut self) {
        let progress = &mut self.transcript.chat_extras.goal_progress;
        progress.expanded = !progress.expanded;
        self.mark_dirty();
    }

    /// Stop sending the goal with requests.
    pub fn pause_goal(&mut self) {
        if self.goal_status() == Some(GoalStatus::Active) {
            self.goal_tick();
            let progress = &mut self.transcript.chat_extras.goal_progress;
            progress.status = GoalStatus::Paused;
            progress.last_tick = None;
            self.mark_dirty();
        }
    }

    /// Send the goal with requests again (also after it was reported met).
    pub fn resume_goal(&mut self) {
        if matches!(
            self.goal_status(),
            Some(GoalStatus::Paused | GoalStatus::Met)
        ) {
            let progress = &mut self.transcript.chat_extras.goal_progress;
            progress.status = GoalStatus::Active;
            if let Some(check) = progress.check.as_mut() {
                check.rearm();
            }
            self.mark_dirty();
        }
    }

    /// A new goal starts from nothing.
    pub(crate) fn reset_goal_progress(&mut self) {
        if let Some(check) = self.transcript.chat_extras.goal_progress.check.as_mut() {
            check.cancel();
        }
        self.transcript.chat_extras.goal_progress = GoalProgress::default();
    }

    /// Count working time while a turn runs under an active goal. True when the shown seconds moved.
    pub(crate) fn goal_tick(&mut self) -> bool {
        if self.goal().is_none() {
            return false;
        }
        let before = self.goal_elapsed_secs();
        let working =
            self.busy() && self.transcript.chat_extras.goal_progress.status == GoalStatus::Active;
        let now = self.store.clock.now();
        let progress = &mut self.transcript.chat_extras.goal_progress;
        if working {
            if let Some(last) = progress.last_tick {
                progress.accrued += now.saturating_duration_since(last);
            }
            progress.last_tick = Some(now);
        } else if let Some(last) = progress.last_tick.take() {
            progress.accrued += now.saturating_duration_since(last);
        }
        self.goal_elapsed_secs() != before
    }

    /// What the check decided: the banner's status and its last-check text.
    pub(crate) fn settle_goal(&mut self, status: GoalStatus, note: String) {
        let progress = &mut self.transcript.chat_extras.goal_progress;
        progress.status = status;
        progress.last_check = Some(lumen_core::textutil::head(&note, CHECK_CHARS).to_owned());
        if status != GoalStatus::Active {
            progress.last_tick = None;
        }
        self.mark_dirty();
    }

    /// The check after a turn ended well: reads the agent's `Goal check:` line, falling back to the
    /// end of the reply, and marks the goal met when the agent says so.
    pub(crate) fn goal_check_after_turn(&mut self, session: &str, reply: &str) {
        if self.goal_for_prompt().is_none() {
            return;
        }
        self.goal_tick();
        if self.goal_has_check() {
            self.run_goal_check(session);
            return;
        }
        let (met, text) = match parse_goal_check(reply) {
            Some(found) => found,
            None => {
                let tail = reply
                    .trim()
                    .rsplit("\n\n")
                    .next()
                    .unwrap_or_default()
                    .trim();
                (
                    false,
                    lumen_core::textutil::head(tail, CHECK_CHARS).to_owned(),
                )
            }
        };
        let progress = &mut self.transcript.chat_extras.goal_progress;
        progress.checks += 1;
        if !text.is_empty() {
            progress.last_check = Some(text);
        }
        if met {
            progress.status = GoalStatus::Met;
            progress.last_tick = None;
        }
        self.mark_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_line_is_read_from_the_end_of_a_reply() {
        let reply = "Done with the tests.\n\n**Goal check:** met - every test passes";
        assert_eq!(
            parse_goal_check(reply),
            Some((true, "met - every test passes".to_owned()))
        );
        let reply = "Half way.\nGoal check: continue - the docs are missing\n";
        assert_eq!(
            parse_goal_check(reply),
            Some((false, "continue - the docs are missing".to_owned()))
        );
        assert_eq!(parse_goal_check("no marker here"), None);
    }
}

/// Height of the banner's one-line row (`py-1` around 24px buttons).
const BANNER_ROW_H: f32 = 32.0;
/// Width of one banner action (`size-6`).
const GOAL_ACTION_W: f32 = 24.0;
/// Width of the three actions (clear, pause or resume, expand).
const GOAL_ACTIONS_W: f32 = 3.0 * GOAL_ACTION_W;

/// What the banner paints for a lane: its wrapped text, and the heights.
#[derive(Clone, Debug, Default)]
pub struct GoalBannerLayout {
    /// Status label, objective and elapsed time wrapped into lines (one line when collapsed).
    pub lines: Vec<String>,
    /// Characters of the first line that belong to the status label.
    pub label_chars: usize,
    /// Wrapped lines of the last check (shown expanded).
    pub check_lines: Vec<String>,
    /// Width of the text column.
    pub text_w: f32,
    /// Height of the row of text and actions.
    pub row_h: f32,
    /// Height of the last-check panel (0 collapsed or without a check).
    pub panel_h: f32,
    /// Banner height including its bottom rule.
    pub total_h: f32,
}

fn goal_measure(text: &str, bold: bool) -> f32 {
    lumen_input::measure_text(text, 12.0, bold, false)
}

pub(crate) fn elapsed_text(secs: u64) -> String {
    let (hours, minutes) = (secs / 3600, secs % 3600 / 60);
    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m {}s", secs % 60)
    } else {
        format!("{secs}s")
    }
}

impl State {
    /// The localized status label of the banner.
    #[must_use]
    pub fn goal_label(&self) -> String {
        lumen_i18n::tr(match self.goal_status() {
            Some(GoalStatus::Paused) => "chat.goal.paused",
            Some(GoalStatus::Met) => "chat.goal.met",
            _ if self.goal_pursuing() => "chat.goal.pursuing",
            _ => "chat.goal.set",
        })
    }

    /// The localized "N checks" text, empty before the first check.
    #[must_use]
    pub fn goal_checks_text(&self) -> String {
        match self.goal_checks() {
            0 => String::new(),
            1 => lumen_i18n::tr("chat.goal.check_one"),
            n => lumen_i18n::tr_args(
                "a11y_i18n.plural.chat.goal.checks",
                &[("n", lumen_i18n::Arg::Usize(n as usize))],
            ),
        }
    }

    /// Wrapped text and heights of the goal banner in a composer lane `lane_w` wide.
    #[must_use]
    pub fn goal_banner_layout(&self, lane_w: f32) -> GoalBannerLayout {
        let Some(goal) = self.goal() else {
            return GoalBannerLayout::default();
        };
        let label = self.goal_label();
        let elapsed = elapsed_text(self.goal_elapsed_secs());
        let combined = format!("{label} {goal} \u{2022} {elapsed}");
        let checks = self.goal_checks_text();
        let checks_w = if checks.is_empty() {
            0.0
        } else {
            goal_measure(&checks, false).ceil() + 1.0 + 8.0
        };
        // `pl-3`, 14px glyph, gap 8, text, checks, actions, `pr-1`.
        let text_w =
            (lane_w - 2.0 - 12.0 - 14.0 - 8.0 - checks_w - 8.0 - GOAL_ACTIONS_W - 16.0 - 4.0)
                .max(60.0);
        let expanded = self.goal_expanded();
        let lines = if expanded {
            lumen_core::textfield::wrap::layout(&combined, text_w, &|s| goal_measure(s, false))
                .lines
                .iter()
                .map(|line| combined[line.start..line.end].trim_end().to_owned())
                .collect()
        } else {
            vec![combined]
        };
        let text_h = lines.len() as f32 * 16.0 + 4.0;
        let row_h = if expanded {
            (text_h + 8.0).max(BANNER_ROW_H)
        } else {
            BANNER_ROW_H
        };
        let check_lines: Vec<String> = match (expanded, self.goal_last_check()) {
            (true, Some(check)) => {
                let width = lane_w - 2.0 - 24.0;
                lumen_core::textfield::wrap::layout(check, width, &|s| {
                    lumen_input::measure_text(s, 13.0, false, false)
                })
                .lines
                .iter()
                .map(|line| check[line.start..line.end].trim_end().to_owned())
                .collect()
            }
            _ => Vec::new(),
        };
        // `pt-1 pb-2` around a 16px title (`mb-1`) and the text, in a `max-h-40` box.
        let panel_h = if check_lines.is_empty() {
            0.0
        } else {
            (4.0 + 20.0 + check_lines.len() as f32 * 20.0 + 8.0).min(160.0)
        };
        GoalBannerLayout {
            label_chars: label.chars().count(),
            lines,
            check_lines,
            text_w,
            row_h,
            panel_h,
            total_h: row_h + panel_h + 1.0,
        }
    }

    /// Height the composer reserves for the goal banner in a lane `lane_w` wide.
    pub(crate) fn goal_banner_h(&self, lane_w: f32) -> f32 {
        if self.goal().is_some() {
            self.goal_banner_layout(lane_w).total_h
        } else {
            0.0
        }
    }
}
