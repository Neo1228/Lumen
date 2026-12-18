use crate::window::state::{
    clamp_surface_size, normalize_scale, plan_resize, rescale_logical_cursor,
    rescale_pointer_anchors,
};

#[test]
fn window_shape_scales_and_drops_in_fullscreen() {
    use crate::window::state::window_shape_for;
    use lumen_ui::Color;
    let line = Some(Color::rgba(255, 255, 255, 20));
    let shape = window_shape_for(true, 10.0, line, 2.0, false).unwrap();
    assert_eq!(
        (shape.radius, shape.outline_width, shape.outline),
        (20.0, 2.0, line)
    );
    assert_eq!(window_shape_for(true, 10.0, line, 2.0, true), None);
    assert_eq!(window_shape_for(false, 10.0, line, 2.0, false), None);
    assert_eq!(window_shape_for(true, 0.0, line, 2.0, false), None);
    assert_eq!(window_shape_for(true, f32::NAN, line, 2.0, false), None);
    // Invalid scale falls back to 1.
    assert_eq!(
        window_shape_for(true, 10.0, None, 0.0, false)
            .unwrap()
            .radius,
        10.0
    );
}

#[test]
fn surface_size_clamps_to_gpu_limit_and_rejects_zero() {
    assert_eq!(clamp_surface_size(0, 100, 8192), None);
    assert_eq!(clamp_surface_size(100, 0, 8192), None);
    assert_eq!(clamp_surface_size(100, 100, 0), None);
    assert_eq!(clamp_surface_size(100, 50, 8192), Some((100, 50)));
    assert_eq!(clamp_surface_size(u32::MAX, 9000, 8192), Some((8192, 8192)));
}

#[test]
fn scale_normalization_rejects_invalid_values() {
    assert_eq!(normalize_scale(2.0), 2.0);
    assert_eq!(normalize_scale(0.0), 1.0);
    assert_eq!(normalize_scale(-1.0), 1.0);
    assert_eq!(normalize_scale(f32::NAN), 1.0);
    assert_eq!(normalize_scale(f32::INFINITY), 1.0);
}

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
fn resize_plan_tracks_surface_logical_size_and_scale() {
    let plan = plan_resize(
        (800, 600),
        (800.0, 600.0),
        1.0,
        (1600, 1200),
        2.0,
        8192,
        false,
    )
    .unwrap();
    assert_eq!(plan.surface, (1600, 1200));
    assert_eq!(plan.logical, (800.0, 600.0));
    assert!(plan.reconfigure && plan.scale_changed && plan.force_render);
    assert!(!plan.size_changed, "logical size is unchanged on a 2x move");
    // Oversized windows clamp to the GPU limit; invalid scale falls back to 1.
    let clamped = plan_resize(
        (100, 100),
        (100.0, 100.0),
        1.0,
        (20_000, 50),
        f32::NAN,
        8192,
        false,
    )
    .unwrap();
    assert_eq!(clamped.surface, (8192, 50));
    assert_eq!(clamped.scale, 1.0);
    // Scale-only change (monitor with another DPI, same pixel size).
    let dpi = plan_resize(
        (800, 600),
        (800.0, 600.0),
        1.0,
        (800, 600),
        2.0,
        8192,
        false,
    )
    .unwrap();
    assert!(!dpi.reconfigure && dpi.scale_changed && dpi.size_changed && dpi.redraw);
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
