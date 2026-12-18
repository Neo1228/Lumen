//! Closed-form damped spring (unit mass): `x'' = -k (x - target) - c x'`.
//!
//! The solution is evaluated for the whole frame interval at once, so the
//! result depends on the elapsed time only, never on how it was sliced into
//! frames: a dropped frame lands where sixty small steps would have, and no
//! stiffness can make the integration blow up (a fixed-step integrator does
//! once `omega * h` nears 2).

/// Advance one axis by `dt` seconds. Returns the new `(position, velocity)`.
/// A non-positive or non-finite stiffness snaps to the target.
pub(super) fn spring_step(
    position: f32,
    velocity: f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt: f32,
) -> (f32, f32) {
    let (k, c) = (f64::from(stiffness), f64::from(damping.max(0.0)));
    if !(k.is_finite() && k > 0.0 && c.is_finite()) {
        return (target, 0.0);
    }
    let t = f64::from(dt.max(0.0));
    let (d0, v0) = (f64::from(position - target), f64::from(velocity));
    let omega = k.sqrt();
    let zeta = c / (2.0 * omega);
    let (d, v) = if (zeta - 1.0).abs() < 1e-6 {
        // Critically damped.
        let decay = (-omega * t).exp();
        let b = v0 + omega * d0;
        (decay * (d0 + b * t), decay * (v0 - omega * b * t))
    } else if zeta < 1.0 {
        let alpha = zeta * omega;
        let wd = omega * (1.0 - zeta * zeta).sqrt();
        let decay = (-alpha * t).exp();
        let b = (v0 + alpha * d0) / wd;
        let (sin, cos) = (wd * t).sin_cos();
        let d = decay * (d0 * cos + b * sin);
        let v = decay * ((b * wd - alpha * d0) * cos - (d0 * wd + alpha * b) * sin);
        (d, v)
    } else {
        let root = omega * (zeta * zeta - 1.0).sqrt();
        let (r1, r2) = (-zeta * omega + root, -zeta * omega - root);
        let c2 = (v0 - r1 * d0) / (r2 - r1);
        let c1 = d0 - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    };
    let (x, v) = (f64::from(target) + d, v);
    if x.is_finite() && v.is_finite() {
        (x as f32, v as f32)
    } else {
        (target, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(k: f32, c: f32, frames: &[f32]) -> (f32, f32) {
        let (mut x, mut v) = (0.0, 0.0);
        for dt in frames {
            (x, v) = spring_step(x, v, 100.0, k, c, *dt);
        }
        (x, v)
    }

    #[test]
    fn the_result_does_not_depend_on_how_time_is_sliced() {
        for (k, c) in [(700.0, 46.0), (220.0, 28.0), (400.0, 40.0), (100.0, 80.0)] {
            let one = run(k, c, &[0.2]);
            let many = run(k, c, &[0.2 / 50.0; 50]);
            let dropped = run(k, c, &[0.05, 0.1, 0.05]);
            for other in [many, dropped] {
                assert!(
                    (one.0 - other.0).abs() < 1e-2,
                    "k={k} c={c}: {one:?} vs {other:?}"
                );
                assert!(
                    (one.1 - other.1).abs() < 1e-1,
                    "k={k} c={c}: {one:?} vs {other:?}"
                );
            }
        }
    }

    #[test]
    fn it_settles_on_the_target_in_every_damping_regime() {
        for (k, c) in [(700.0, 46.0), (400.0, 40.0), (100.0, 80.0)] {
            let (x, v) = run(k, c, &[12.0]);
            assert!((x - 100.0).abs() < 1e-3 && v.abs() < 1e-3, "k={k} c={c}");
        }
    }

    #[test]
    fn extreme_stiffness_stays_finite_and_converges() {
        let (x, v) = run(1.0e9, 1.0e4, &[0.016]);
        assert!(x.is_finite() && v.is_finite());
        assert!((x - 100.0).abs() < 1.0);
    }

    #[test]
    fn degenerate_parameters_snap_to_the_target() {
        assert_eq!(spring_step(1.0, 5.0, 9.0, 0.0, 1.0, 0.1), (9.0, 0.0));
        assert_eq!(spring_step(1.0, 5.0, 9.0, f32::NAN, 1.0, 0.1), (9.0, 0.0));
        assert_eq!(spring_step(1.0, 5.0, 9.0, -4.0, 1.0, 0.1), (9.0, 0.0));
        // No time, no movement.
        assert_eq!(spring_step(1.0, 5.0, 9.0, 100.0, 5.0, 0.0), (1.0, 5.0));
    }

    #[test]
    fn an_underdamped_spring_overshoots_once_before_settling() {
        let (mut x, mut v) = (0.0_f32, 0.0_f32);
        let mut peak = 0.0_f32;
        for _ in 0..120 {
            (x, v) = spring_step(x, v, 100.0, 700.0, 20.0, 1.0 / 60.0);
            peak = peak.max(x);
        }
        assert!(peak > 100.0, "overshoot");
        assert!((x - 100.0).abs() < 0.5);
    }
}
