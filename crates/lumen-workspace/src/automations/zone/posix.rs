//! POSIX TZ strings (`EST5EDT,M3.2.0,M11.1.0`), the footer of a TZif v2+ file that describes every
//! year after the last explicit transition (RFC 8536 section 3.3, POSIX.1-2017 section 8.3).

use super::civil::{days_from_civil, is_leap, weekday_of};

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
    super::civil::civil_from_days(local_seconds.div_euclid(86_400)).0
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
            let month_len = super::civil::days_in_month(year, month);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn us_eastern_rule_matches_the_2025_changes() {
        let zone = PosixZone::parse("EST5EDT,M3.2.0,M11.1.0").unwrap_or(PosixZone {
            std_offset: 0,
            dst: None,
        });
        // 2025-03-09 07:00:00 UTC and 2025-11-02 06:00:00 UTC.
        let (spring, fall) = (1_741_503_600, 1_762_063_200);
        assert_eq!(zone.offset_at(spring - 1), -5 * 3_600);
        assert_eq!(zone.offset_at(spring), -4 * 3_600);
        assert_eq!(zone.offset_at(fall - 1), -4 * 3_600);
        assert_eq!(zone.offset_at(fall), -5 * 3_600);
        assert_eq!(
            zone.change_at_or_before(spring + 5),
            Some((spring, -5 * 3_600, -4 * 3_600))
        );
    }

    #[test]
    fn southern_half_hour_zone_and_negative_hour_rules() {
        // Lord Howe: UTC+10:30, DST +11 from the first Sunday of October 02:00 to the first of April 02:00.
        let lord_howe = PosixZone::parse("<+1030>-10:30<+11>-11,M10.1.0,M4.1.0");
        assert!(lord_howe.is_ok(), "{lord_howe:?}");
        let lord_howe = lord_howe.unwrap_or(PosixZone {
            std_offset: 0,
            dst: None,
        });
        assert_eq!(lord_howe.std_offset, 10 * 3_600 + 1_800);
        assert_eq!(lord_howe.offset_at(1_751_000_000), 10 * 3_600 + 1_800); // June: standard
        assert_eq!(lord_howe.offset_at(1_767_000_000), 11 * 3_600); // December: DST
        // `/-1` (Greenland-style): one hour before midnight.
        let zone = PosixZone::parse("<-02>2<-01>,M3.5.0/-1,M10.5.0/0");
        assert!(zone.is_ok(), "{zone:?}");
    }

    #[test]
    fn julian_forms_and_bad_rules() {
        assert!(PosixZone::parse("EST5EDT,J60,J300").is_ok());
        assert!(PosixZone::parse("EST5EDT,59/3,300").is_ok());
        for bad in [
            "",
            "5",
            "EST",
            "EST5EDT",
            "EST5EDT,M13.1.0,M11.1.0",
            "EST5EDT,M3.0.0,M11.1.0",
            "EST5EDT,M3.2.7,M11.1.0",
            "EST5EDT,M3.2.0,M11.1.0,x",
            "<EST5EDT,M3.2.0,M11.1.0",
            "EST5EDT,J0,J300",
            "EST99999999999999999999",
            "EST2147483647",
            "EST24:60:60",
            "EST1:2147483:0",
        ] {
            assert!(PosixZone::parse(bad).is_err(), "should fail: {bad}");
        }
        assert!(PosixZone::parse("EST24").is_ok());
        assert!(PosixZone::parse("EST167:59:59").is_ok());
    }

    #[test]
    fn last_week_rule_stays_inside_the_month() {
        // Europe: last Sunday of March / October; 2025-03-30 and 2025-10-26, 01:00 UTC.
        let zone = PosixZone::parse("GMT0BST,M3.5.0/1,M10.5.0");
        assert!(zone.is_ok());
        let zone = zone.unwrap_or(PosixZone {
            std_offset: 0,
            dst: None,
        });
        let changes = zone.changes(2025, 2025);
        assert_eq!(changes[0].0, 1_743_296_400); // 2025-03-30 01:00 UTC
        assert_eq!(changes[1].0, 1_761_440_400); // 2025-10-26 02:00 BST = 01:00 UTC
        assert_eq!((changes[1].1, changes[1].2), (3_600, 0));
    }
}
