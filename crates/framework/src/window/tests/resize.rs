use crate::window::resize::PendingResize;

#[test]
fn a_resize_storm_applies_only_the_last_size_once() {
    let mut pending = PendingResize::default();
    let mut redraw_requests = 0;
    for step in 0..100_u32 {
        redraw_requests += u32::from(pending.push(800 + step, 600 + step));
    }
    assert_eq!(redraw_requests, 1, "one redraw request per storm");
    assert_eq!(pending.take(), Some((899, 699)));
    assert_eq!(pending.take(), None, "applied once");
    // The next storm asks for a redraw again.
    assert!(pending.push(10, 10));
}

#[test]
fn clearing_drops_the_queued_size() {
    let mut pending = PendingResize::default();
    pending.push(640, 480);
    pending.clear();
    assert_eq!(pending.take(), None);
}
