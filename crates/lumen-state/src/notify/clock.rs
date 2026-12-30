//! The host's UTC offset for quiet hours and clock labels, read off the UI thread.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use lumen_workspace::automations::LocalZone;

/// How often the system zone is read again: a change of zone shows within this.
const ZONE_REREAD: Duration = Duration::from_secs(30);
/// How long the first question waits for the answer (`tzutil` on Windows). The caller can be the
/// UI thread, so the wait stays short; a late answer is taken on the next call.
const FIRST_READ: Duration = Duration::from_millis(200);

/// Minutes east of UTC at `unix`, for quiet hours and clock labels. DST follows from the
/// zone's own rules; the zone itself is read again now and then.
pub(super) fn local_offset_minutes_at(unix: i64) -> i32 {
    static CLOCK: std::sync::Mutex<Clock> = std::sync::Mutex::new(Clock::new());
    CLOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .offset_minutes(unix, Instant::now(), system_zone)
}

fn system_zone() -> Option<LocalZone> {
    // On Windows `LocalZone::system` also falls back to the registry's current offset.
    LocalZone::system()
        // A plain `TZ=+09:00`, which names no zone.
        .or_else(|| {
            fixed_zone(parse_fixed_offset(
                &lumen_common::proc::login_env::var("TZ").ok()?,
            )?)
        })
}

/// A zone that is always `minutes` east of UTC.
fn fixed_zone(minutes: i32) -> Option<LocalZone> {
    let hours = minutes.unsigned_abs() / 60;
    // POSIX counts west of UTC, so the sign turns around.
    let sign = if minutes < 0 { '+' } else { '-' };
    LocalZone::from_tz(&format!(
        "UTC{sign}{hours}:{:02}",
        minutes.unsigned_abs() % 60
    ))
}

/// The system zone as last read, and the read in flight.
struct Clock {
    zone: Option<LocalZone>,
    asked: Option<Instant>,
    answer: Option<Receiver<Option<LocalZone>>>,
}

impl Clock {
    const fn new() -> Self {
        Self {
            zone: None,
            asked: None,
            answer: None,
        }
    }

    /// The offset at `unix`, asking `read` on a thread of its own when the zone is old at
    /// `now`. A read that fails keeps the last zone; UTC until one succeeds.
    fn offset_minutes(
        &mut self,
        unix: i64,
        now: Instant,
        read: impl FnOnce() -> Option<LocalZone> + Send + 'static,
    ) -> i32 {
        let old = self
            .asked
            .is_none_or(|at| now.saturating_duration_since(at) >= ZONE_REREAD);
        if old && self.answer.is_none() {
            // Unbounded: one answer.
            let (sender, answer) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(read());
            });
            self.answer = Some(answer);
            if self.asked.is_none()
                && let Some(answer) = &self.answer
                && let Ok(zone) = answer.recv_timeout(FIRST_READ)
            {
                self.zone = zone;
                self.answer = None;
            }
            self.asked = Some(now);
        }
        if let Some(answer) = &self.answer {
            match answer.try_recv() {
                Ok(zone) => {
                    self.zone = zone.or_else(|| self.zone.take());
                    self.answer = None;
                }
                Err(TryRecvError::Disconnected) => self.answer = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        self.zone
            .as_ref()
            .map_or(0, |zone| zone.offset_seconds_at(unix) / 60)
    }
}

fn parse_fixed_offset(raw: &str) -> Option<i32> {
    let raw = raw.trim();
    let sign = match raw.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = raw[1..].chars().filter(|ch| *ch != ':').collect();
    if digits.len() != 4 || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[0..2].parse().ok()?;
    let minutes: i32 = digits[2..4].parse().ok()?;
    Some(sign * (hours * 60 + minutes))
}

#[cfg(test)]
#[cfg(unix)]
fn tzif_offset_minutes(data: &[u8], now: i64) -> Option<i32> {
    LocalZone::from_tzif(data).map(|zone| zone.offset_seconds_at(now) / 60)
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    fn tzif_v2(transitions: &[(i64, u8)], offsets: &[i32]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"TZif2");
        out.extend_from_slice(&[0u8; 15]);
        // First 32-bit block: no transitions, one type, one abbreviation char.
        for value in [0u32, 0, 0, 0, 1, 1] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        out.extend_from_slice(&[0u8; 6]);
        out.push(0);
        // Second header.
        out.extend_from_slice(b"TZif2");
        out.extend_from_slice(&[0u8; 15]);
        for value in [
            0u32,
            0,
            0,
            transitions.len() as u32,
            offsets.len() as u32,
            1,
        ] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        for &(at, _) in transitions {
            out.extend_from_slice(&at.to_be_bytes());
        }
        for &(_, index) in transitions {
            out.push(index);
        }
        for &offset in offsets {
            out.extend_from_slice(&(offset * 60).to_be_bytes());
            out.push(0);
            out.push(0);
        }
        out.push(0);
        out
    }

    #[test]
    fn tzif_offset_follows_transitions() {
        let data = tzif_v2(&[(1_000, 1), (5_000, 0)], &[60, 120]);
        assert_eq!(tzif_offset_minutes(&data, 500), Some(60));
        assert_eq!(tzif_offset_minutes(&data, 2_000), Some(120));
        assert_eq!(tzif_offset_minutes(&data, 9_000), Some(60));
        assert_eq!(tzif_offset_minutes(b"not a zone", 0), None);
    }

    #[test]
    fn fixed_tz_offsets_parse() {
        assert_eq!(parse_fixed_offset("+09:00"), Some(540));
        assert_eq!(parse_fixed_offset("-0530"), Some(-330));
        assert_eq!(parse_fixed_offset("UTC"), None);
    }

    /// Wait for the read in flight, as a later tick would find it done.
    fn settle(clock: &mut Clock, unix: i64, now: Instant) -> i32 {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let minutes = clock.offset_minutes(unix, now, || None);
            if clock.answer.is_none() || Instant::now() > deadline {
                return minutes;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn notify_builds_a_fixed_zone_from_minutes() {
        // The registry parsing moved to lumen-workspace (zone::reads_the_windows_active_bias).
        assert_eq!(
            fixed_zone(-210).map(|zone| zone.offset_seconds_at(0)),
            Some(-12_600)
        );
    }

    #[test]
    fn the_clock_follows_dst_and_a_changed_zone() {
        // 2026-01-15 and 2026-07-15, 12:00 UTC.
        let (january, july) = (1_768_478_400, 1_784_116_800);
        let berlin = || LocalZone::from_tz("CET-1CEST,M3.5.0,M10.5.0/3");
        let start = Instant::now();
        let mut clock = Clock::new();
        assert_eq!(clock.offset_minutes(january, start, berlin), 60);
        // The season comes from the zone's rule, with no new read.
        assert_eq!(clock.offset_minutes(july, start, || None), 120);
        // The person moves to Seoul: seen at the next read, not before.
        let seoul = || LocalZone::from_tz("KST-9");
        assert_eq!(clock.offset_minutes(july, start, seoul), 120);
        let later = start + ZONE_REREAD;
        clock.offset_minutes(july, later, seoul);
        assert_eq!(settle(&mut clock, july, later), 540);
        // A read that fails keeps what was known.
        assert_eq!(settle(&mut clock, july, later + ZONE_REREAD), 540);
    }
}
