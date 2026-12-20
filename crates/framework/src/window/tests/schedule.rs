//! Idle wake scheduling: deadlines never go backwards or stay in the past, and a
//! background window does not wake for a caret it is not drawing.

use std::time::{Duration, Instant};

use crate::window::schedule::next_wake;

#[test]
fn next_wake_keeps_earlier_future_deadlines_and_drops_stale_ones() {
    let now = Instant::now();
    let earlier = now + Duration::from_millis(100);
    let later = now + Duration::from_millis(500);
    // An existing future timer sooner than the new delay is kept.
    assert_eq!(
        next_wake(Some(earlier), now, Duration::from_millis(500)),
        earlier
    );
    // A new sooner delay replaces a later existing timer.
    assert_eq!(
        next_wake(Some(later), now, Duration::from_millis(100)),
        earlier
    );
    // A deadline that already fell due is not kept: keeping it would make the
    // event loop wake immediately for a second redraw.
    let past = now - Duration::from_millis(10);
    assert_eq!(
        next_wake(Some(past), now, Duration::from_millis(500)),
        later
    );
    // Same instant as `now` is due already.
    assert_eq!(next_wake(Some(now), now, Duration::from_millis(500)), later);
    // Clamped: never sooner than 1 ms, never longer than an hour (None: 2^31 s).
    let floor = next_wake(None, now, Duration::ZERO);
    assert_eq!(floor, now + Duration::from_millis(1));
    let far = Duration::from_secs(u64::from(u32::MAX));
    assert_eq!(next_wake(None, now, far), now + Duration::from_secs(3600));
}
