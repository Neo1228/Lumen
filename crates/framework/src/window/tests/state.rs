use crate::window::state::{plan_resize, rescale_logical_cursor, rescale_pointer_anchors};

#[test]
fn logical_cursor_keeps_physical_position_across_scale_change() {
    assert_eq!(
        rescale_logical_cursor((100.0, 50.0), 1.0, 2.0),
        (50.0, 25.0)
    );
    assert_eq!(
        rescale_logical_cursor((50.0, 25.0), 2.0, 1.0),
        (100.0, 50.0)
    );
    assert_eq!(rescale_logical_cursor((10.0, 10.0), 2.0, 2.0), (10.0, 10.0));
}

#[test]
fn zero_sized_resize_is_skipped_and_restore_forces_a_frame() {
    // Minimise reports 0x0: keep the surface.
    assert_eq!(
        plan_resize((800, 600), (800.0, 600.0), 1.0, (0, 0), 1.0, 8192, false),
        None
    );
    assert_eq!(
        plan_resize((800, 600), (800.0, 600.0), 1.0, (800, 0), 1.0, 8192, false),
        None
    );
    // Restore reports the very same size: nothing changed, yet a frame and a
    // swapchain reconfigure are required.
    let plan = plan_resize((800, 600), (800.0, 600.0), 1.0, (800, 600), 1.0, 8192, true).unwrap();
    assert!(plan.reconfigure && plan.force_render && plan.redraw);
    assert!(!plan.size_changed && !plan.scale_changed);
    // A repeated identical resize in steady state does nothing at all.
    let idle = plan_resize(
        (800, 600),
        (800.0, 600.0),
        1.0,
        (800, 600),
        1.0,
        8192,
        false,
    )
    .unwrap();
    assert!(!idle.reconfigure && !idle.force_render && !idle.redraw);
}

#[test]
fn scale_change_mid_drag_keeps_the_press_origin_physical() {
    // Pressed at logical (100, 40) on a 1x display, pointer now at (140, 40).
    let (cursor, origin) = rescale_pointer_anchors((140.0, 40.0), Some((100.0, 40.0)), 1.0, 2.0);
    assert_eq!(cursor, (70.0, 20.0));
    assert_eq!(origin, Some((50.0, 20.0)));
    // The drag distance is unchanged in physical px (40 -> 20 logical at 2x).
    assert_eq!((cursor.0 - origin.unwrap().0).abs(), 20.0);
    // No press in flight: nothing to rescale; same scale is a no-op.
    assert_eq!(
        rescale_pointer_anchors((1.0, 2.0), None, 2.0, 2.0),
        ((1.0, 2.0), None)
    );
}

#[test]
fn lost_surface_recovery_escalates_to_the_device() {
    use crate::window::gpu::{LostSurface, recovery_after_lost};
    // First loss: a new surface on the same device. A second loss in a row,
    // without a presented frame in between: the device is bad.
    assert_eq!(recovery_after_lost(0), LostSurface::RecreateSurface);
    assert_eq!(recovery_after_lost(1), LostSurface::RecreateSurface);
    assert_eq!(recovery_after_lost(2), LostSurface::RecreateDevice);
    assert_eq!(recovery_after_lost(50), LostSurface::RecreateDevice);
}
