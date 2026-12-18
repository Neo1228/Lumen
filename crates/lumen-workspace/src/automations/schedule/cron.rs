//! A compiled cron expression and its firing rule in a time zone.
//!
//! Firing rule (Vixie/ISC cron semantics, the behaviour `cron(8)` documents for DST changes):
//! * A schedule whose hour field names fewer than all 24 hours is a *fixed-time* schedule (`30 2 * * *`,
//!   `0 9,17 * * 1-5`). It fires **once per wall-clock occurrence**:
//!   * if its time falls in a spring-forward gap (02:30 on the night 02:00 jumps to 03:00) it fires at the
//!     first minute after the gap (03:00), once;
//!   * if its time falls in a fall-back overlap (01:30 happens twice) it fires on the first pass only.
//! * A schedule that matches every hour (`*/15 * * * *`, `@hourly`) is *interval-like*: it fires at every
//!   real minute whose wall clock matches, so it keeps its rhythm through a change (an hourly job fires twice
//!   in the repeated hour, and the skipped hour simply has no runs).

use super::super::zone::Zone;
use super::super::zone::civil::{civil_from_days, weekday_of};
use super::fields::expand_field;
use crate::error::WorkspaceError;
use std::sync::Arc;

/// Parsed bit sets for the 5 cron fields, plus the zone the fields are read in.
///
/// Day-of-week `7` is folded onto `0` (Sunday). `dom_star`/`dow_star` record a leading `*` so the
/// standard "either day field matches" rule can be applied.
#[derive(Clone, Debug)]
pub(super) struct Cron {
    zone: Arc<Zone>,
    minutes: u64,
    hours: u32,
    doms: u32,
    months: u16,
    dows: u8,
    dom_star: bool,
    dow_star: bool,
}

fn bits(values: &[u32]) -> u64 {
    values.iter().fold(0, |acc, &value| acc | (1 << value))
}

impl Cron {
    /// Compile the five canonical fields (`min hour dom mon dow`).
    pub(super) fn compile(body: &str, zone: Arc<Zone>) -> Result<Self, WorkspaceError> {
        let fields: Vec<&str> = body.split_whitespace().collect();
        let [minute, hour, dom, month, dow] = fields.as_slice() else {
            return Err(format!("invalid schedule '{body}'").into());
        };
        let dows = expand_field(dow, 0, 7)?
            .into_iter()
            .map(|value| value % 7)
            .collect::<Vec<_>>();
        Ok(Self {
            zone,
            minutes: bits(&expand_field(minute, 0, 59)?),
            hours: bits(&expand_field(hour, 0, 23)?) as u32,
            doms: bits(&expand_field(dom, 1, 31)?) as u32,
            months: bits(&expand_field(month, 1, 12)?) as u16,
            dows: bits(&dows) as u8,
            dom_star: dom.starts_with('*'),
            dow_star: dow.starts_with('*'),
        })
    }

    /// Fixed-time (fires once per wall-clock occurrence) rather than interval-like.
    fn is_fixed_time(&self) -> bool {
        self.hours.count_ones() < 24
    }

    /// Does the calendar day match month / day-of-month / day-of-week?
    fn day_matches(&self, day_number: i64) -> bool {
        let (_year, month, day) = civil_from_days(day_number);
        let dom_match = self.doms & (1 << day) != 0;
        let dow_match = self.dows & (1 << weekday_of(day_number)) != 0;
        // Standard cron: when both day fields are restricted (neither starts with `*`), either may
        // match; otherwise both must match.
        let day_match = if self.dom_star || self.dow_star {
            dom_match && dow_match
        } else {
            dom_match || dow_match
        };
        day_match && self.months & (1 << month) != 0
    }

    /// Do the wall-clock fields of `local` (seconds since the epoch on the zone's clock) match?
    fn matches_wall_clock(&self, local: i64) -> bool {
        let seconds_of_day = local.rem_euclid(86_400);
        let hour = (seconds_of_day / 3_600) as u32;
        let minute = ((seconds_of_day % 3_600) / 60) as u32;
        self.minutes & (1 << minute) != 0
            && self.hours & (1 << hour) != 0
            && self.day_matches(local.div_euclid(86_400))
    }

    /// Does the schedule fire in the real minute `minute` (minutes since the epoch, UTC)?
    pub(super) fn fires_in(&self, minute: i64) -> bool {
        let instant = minute.saturating_mul(60);
        let local = instant.saturating_add(i64::from(self.zone.offset_at(instant)));
        let fixed = self.is_fixed_time();
        if self.matches_wall_clock(local) {
            return !(fixed && self.zone.is_repeat(instant));
        }
        if !fixed {
            return false;
        }
        // The first minute after a spring-forward gap runs whatever the gap swallowed.
        let Some(change) = self
            .zone
            .transition_at_or_before(instant)
            .filter(|change| change.gap() > 0 && change.at.div_euclid(60) == minute)
        else {
            return false;
        };
        let first_skipped = change.at + i64::from(change.before);
        let first_shown = change.at + i64::from(change.after);
        (first_skipped.div_euclid(60)..first_shown.div_euclid(60))
            .any(|skipped| self.matches_wall_clock(skipped * 60))
    }

    /// Real minutes in `(after, upto]` at which the schedule fires, ascending.
    pub(super) fn fires_between(&self, after: i64, upto: i64) -> Vec<i64> {
        let mut out = Vec::new();
        let mut minute = after.saturating_add(1);
        while minute <= upto {
            if let Some(next) = self.skip_ahead(minute) {
                minute = next;
                continue;
            }
            if self.fires_in(minute) {
                out.push(minute);
            }
            minute += 1;
        }
        out
    }

    /// When `minute` cannot fire (its day or, for a fixed-time schedule, its hour does not match), the
    /// next minute worth looking at: the start of the next local day / hour, but never past a change of
    /// offset, so a gap's catch-up minute is still visited.
    fn skip_ahead(&self, minute: i64) -> Option<i64> {
        let instant = minute.saturating_mul(60);
        // The minute a gap ends may run what the gap swallowed, whatever its own hour says.
        if self
            .zone
            .transition_at_or_before(instant)
            .is_some_and(|change| change.at.div_euclid(60) == minute)
        {
            return None;
        }
        let local = instant.saturating_add(i64::from(self.zone.offset_at(instant)));
        let target_local = if !self.day_matches(local.div_euclid(86_400)) {
            (local.div_euclid(86_400) + 1) * 86_400
        } else if self.is_fixed_time()
            && self.hours & (1 << local.rem_euclid(86_400).div_euclid(3_600)) == 0
        {
            (local.div_euclid(3_600) + 1) * 3_600
        } else {
            return None;
        };
        let target = instant.saturating_add(target_local - local);
        let stop = self
            .zone
            .next_transition_after(instant)
            .map_or(target, |change| change.min(target));
        Some(stop.div_euclid(60)).filter(|next| *next > minute)
    }

    /// The first firing after `after` (minutes since the epoch) within `horizon` minutes.
    pub(super) fn next_after(&self, after: i64, horizon: i64) -> Option<i64> {
        // Scan in day-sized windows so a sparse schedule stops at its first hit.
        let mut start = after;
        while start < after.saturating_add(horizon) {
            let end = start
                .saturating_add(1_440)
                .min(after.saturating_add(horizon));
            if let Some(first) = self.fires_between(start, end).first() {
                return Some(*first);
            }
            start = end;
        }
        None
    }
}
