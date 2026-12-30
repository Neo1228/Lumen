//! POSIX TZ strings (`EST5EDT,M3.2.0,M11.1.0`), the footer of a TZif v2+ file that describes every
//! year after the last explicit transition (RFC 8536 section 3.3, POSIX.1-2017 section 8.3).

use lumen_common::civil::{civil_from_days, days_from_civil, days_in_month, is_leap, weekday_of};

/// One side of a yearly DST rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    /// `Mm.w.d`: weekday `d` (0 = Sunday) of week `w` (5 = last) of month `m`.
    MonthWeek { month: u32, week: u32, weekday: u32 },
    /// `Jn`: day 1-365, February 29 never counted.
    Julian(u32),
    /// `n`: day 0-365, February 29 counted.
    Zero(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rule {
    day: Day,
    /// Seconds after local midnight; may be negative or exceed 24 h.
    time: i32,
}

/// `(at, offset before, offset after)`, all in seconds; `at` is a UTC instant.
pub(super) type Change = (i64, i32, i32);

/// Standard offset plus an optional yearly DST rule. Offsets are seconds EAST of UTC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PosixZone {
    pub(super) std_offset: i32,
    dst: Option<(i32, Rule, Rule)>,
}

impl PosixZone {
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let mut cursor = Cursor { rest: text.trim() };
        cursor.name()?;
        let std_offset = -cursor.offset()?;
        if cursor.rest.is_empty() {
            return Ok(Self {
                std_offset,
                dst: None,
            });
        }
        cursor.name()?;
        let dst_offset = if cursor.rest.starts_with([',', ';']) {
            std_offset + 3_600
        } else {
            -cursor.offset()?
        };
        let start = cursor.rule()?;
        let end = cursor.rule()?;
        if !cursor.rest.is_empty() {
            return Err(format!("trailing text '{}' in TZ rule", cursor.rest));
        }
        Ok(Self {
            std_offset,
            dst: Some((dst_offset, start, end)),
        })
    }

    /// The same zone with standard time all year. Standard time is the smaller offset, also
    /// where the database calls the winter side of a rule daylight time.
    #[cfg(any(windows, test))]
    pub(super) fn without_daylight(self) -> Self {
        Self {
            std_offset: self
                .dst
                .map_or(self.std_offset, |(offset, ..)| offset.min(self.std_offset)),
            dst: None,
        }
    }

    #[cfg(any(windows, test))]
    pub(super) fn has_daylight(&self) -> bool {
        self.dst.is_some()
    }

    /// Offset in force at `unix`.
    pub(super) fn offset_at(&self, unix: i64) -> i32 {
        if self.dst.is_none() {
            return self.std_offset;
        }
        let year = year_of(unix.saturating_add(i64::from(self.std_offset)));
        let mut offset = None;
        for change in self.changes(year - 1, year + 1) {
            if change.0 <= unix {
                offset = Some(change.2);
            }
        }
        offset.unwrap_or(self.std_offset)
    }

    /// The last change at or before `unix`.
    pub(super) fn change_at_or_before(&self, unix: i64) -> Option<Change> {
        let year = year_of(unix.saturating_add(i64::from(self.std_offset)));
        self.changes(year - 1, year + 1)
            .into_iter()
            .rfind(|change| change.0 <= unix)
    }

    /// The first change strictly after `unix`.
    pub(super) fn next_change_after(&self, unix: i64) -> Option<i64> {
        let year = year_of(unix.saturating_add(i64::from(self.std_offset)));
        self.changes(year - 1, year + 1)
            .into_iter()
            .map(|change| change.0)
            .find(|at| *at > unix)
    }

    /// Every change of the years `from..=to`, ascending.
    pub(super) fn changes(&self, from: i64, to: i64) -> Vec<Change> {
        let Some((dst_offset, start, end)) = self.dst else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for year in from..=to {
            out.push((
                local_seconds(start, year) - i64::from(self.std_offset),
                self.std_offset,
                dst_offset,
            ));
            out.push((
                local_seconds(end, year) - i64::from(dst_offset),
                dst_offset,
                self.std_offset,
            ));
        }
        out.sort_unstable();
        out
    }
}

fn year_of(local_seconds: i64) -> i64 {
    civil_from_days(local_seconds.div_euclid(86_400)).0
}

/// Seconds since the epoch, on the wall clock, at which `rule` fires in `year`.
fn local_seconds(rule: Rule, year: i64) -> i64 {
    let day = match rule.day {
        Day::MonthWeek {
            month,
            week,
            weekday,
        } => {
            let first = days_from_civil(year, month, 1);
            let ahead = (i64::from(weekday) - i64::from(weekday_of(first)) + 7) % 7;
            let mut day = first + ahead + i64::from(week - 1) * 7;
            let month_len = days_in_month(year, month);
            while day >= first + i64::from(month_len) {
                day -= 7;
            }
            day
        }
        Day::Julian(n) => {
            let leap_shift = i64::from(is_leap(year) && n >= 60);
            days_from_civil(year, 1, 1) + i64::from(n) - 1 + leap_shift
        }
        Day::Zero(n) => days_from_civil(year, 1, 1) + i64::from(n),
    };
    day * 86_400 + i64::from(rule.time)
}

struct Cursor<'a> {
    rest: &'a str,
}

impl Cursor<'_> {
    /// `EST` (3+ letters) or `<+0530>`; the abbreviation itself is not needed.
    fn name(&mut self) -> Result<(), String> {
        if let Some(quoted) = self.rest.strip_prefix('<') {
            let end = quoted.find('>').ok_or("unterminated '<' in TZ rule name")?;
            self.rest = &quoted[end + 1..];
            return Ok(());
        }
        let len = self
            .rest
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        if len < 3 {
            return Err(format!("bad zone name in TZ rule near '{}'", self.rest));
        }
        self.rest = &self.rest[len..];
        Ok(())
    }

    /// `[+-]hh[:mm[:ss]]` in seconds.
    fn offset(&mut self) -> Result<i32, String> {
        let negative = self.rest.starts_with('-');
        if negative || self.rest.starts_with('+') {
            self.rest = &self.rest[1..];
        }
        let end = self
            .rest
            .find(|c: char| !(c.is_ascii_digit() || c == ':'))
            .unwrap_or(self.rest.len());
        let (text, rest) = self.rest.split_at(end);
        let mut seconds = 0_i32;
        let mut parts = 0;
        for (index, part) in text.split(':').enumerate() {
            let value: u32 = part
                .parse()
                .map_err(|_invalid| format!("bad time '{text}' in TZ rule"))?;
            if index > 0 && value > 59 {
                return Err(format!("bad time '{text}' in TZ rule"));
            }
            let factor = match index {
                0 => 3_600,
                1 => 60,
                2 => 1,
                _ => 0,
            };
            let term = value
                .checked_mul(factor)
                .and_then(|term| i32::try_from(term).ok())
                .ok_or_else(|| format!("bad time '{text}' in TZ rule"))?;
            seconds = seconds
                .checked_add(term)
                .ok_or_else(|| format!("bad time '{text}' in TZ rule"))?;
            parts += 1;
        }
        if parts == 0 || parts > 3 || seconds > 167 * 3_600 + 3_599 {
            return Err(format!("bad time '{text}' in TZ rule"));
        }
        self.rest = rest;
        Ok(if negative { -seconds } else { seconds })
    }

    /// `,Mm.w.d[/time]` | `,Jn[/time]` | `,n[/time]`.
    fn rule(&mut self) -> Result<Rule, String> {
        self.rest = self
            .rest
            .strip_prefix([',', ';'])
            .ok_or("TZ rule needs start and end dates")?;
        let end = self.rest.find(['/', ',']).unwrap_or(self.rest.len());
        let (date, rest) = self.rest.split_at(end);
        self.rest = rest;
        let number = |text: &str, max: u32| {
            text.parse::<u32>()
                .ok()
                .filter(|value| *value <= max)
                .ok_or_else(|| format!("bad date '{date}' in TZ rule"))
        };
        let day = if let Some(spec) = date.strip_prefix('M') {
            let mut parts = spec.split('.');
            let (Some(month), Some(week), Some(weekday), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Err(format!("bad date '{date}' in TZ rule"));
            };
            let (month, week, weekday) =
                (number(month, 12)?, number(week, 5)?, number(weekday, 6)?);
            if month == 0 || week == 0 {
                return Err(format!("bad date '{date}' in TZ rule"));
            }
            Day::MonthWeek {
                month,
                week,
                weekday,
            }
        } else if let Some(spec) = date.strip_prefix('J') {
            let day = number(spec, 365)?;
            if day == 0 {
                return Err(format!("bad date '{date}' in TZ rule"));
            }
            Day::Julian(day)
        } else {
            Day::Zero(number(date, 365)?)
        };
        let time = if let Some(after) = self.rest.strip_prefix('/') {
            self.rest = after;
            self.offset()?
        } else {
            7_200
        };
        Ok(Rule { day, time })
    }
}
