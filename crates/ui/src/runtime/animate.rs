use crate::el::El;
use crate::geometry::{Motion, Position};
use crate::runtime::spring::spring_step;
use crate::runtime::{MotionTrack, Runtime};
use std::collections::HashMap;

/// Distance (px) and velocity (px/s) below which a spring counts as at rest.
const REST_DISTANCE_PX: f32 = 0.01;
const REST_VELOCITY_PX_S: f32 = 0.1;

impl<S: 'static> Runtime<S> {
    /// Whether any spring motion is still moving; a host keeps requesting frames while true.
    pub fn animating(&self) -> bool {
        self.motions.values().any(|track| {
            let dx = track.x - track.tx;
            let dy = track.y - track.ty;
            dx.abs() > REST_DISTANCE_PX
                || dy.abs() > REST_DISTANCE_PX
                || track.vx.abs() > REST_VELOCITY_PX_S
                || track.vy.abs() > REST_VELOCITY_PX_S
        })
    }

    pub(super) fn step_motions(&mut self, dt: f32) -> bool {
        if self.motions.is_empty() || dt <= 0.0 {
            return false;
        }
        if self.reduce_motion {
            let mut snapped = false;
            for track in self.motions.values_mut() {
                if track.x != track.tx || track.y != track.ty || track.vx != 0.0 || track.vy != 0.0
                {
                    track.x = track.tx;
                    track.y = track.ty;
                    track.vx = 0.0;
                    track.vy = 0.0;
                    snapped = true;
                }
            }
            return snapped;
        }
        // Closed-form step: the whole (capped by the caller) interval at once, so a
        // dropped frame costs no accuracy and no stiffness can destabilise it.
        let mut moving = false;
        let mut snapped = false;
        for track in self.motions.values_mut() {
            let dx = track.x - track.tx;
            let dy = track.y - track.ty;
            if dx.abs() <= REST_DISTANCE_PX
                && dy.abs() <= REST_DISTANCE_PX
                && track.vx.abs() <= REST_VELOCITY_PX_S
                && track.vy.abs() <= REST_VELOCITY_PX_S
            {
                if track.x != track.tx || track.y != track.ty || track.vx != 0.0 || track.vy != 0.0
                {
                    track.x = track.tx;
                    track.y = track.ty;
                    track.vx = 0.0;
                    track.vy = 0.0;
                    snapped = true;
                }
                continue;
            }
            moving = true;
            let Motion {
                stiffness, damping, ..
            } = track.motion;
            (track.x, track.vx) = spring_step(track.x, track.vx, track.tx, stiffness, damping, dt);
            (track.y, track.vy) = spring_step(track.y, track.vy, track.ty, stiffness, damping, dt);
        }
        moving || snapped
    }
}

pub(super) fn sync_motion(el: &El, motions: &mut HashMap<String, MotionTrack>, generation: u64) {
    if let (Some(key), Some(motion)) = (&el.key, el.style.motion)
        && let Position::Absolute { x, y } | Position::Backdrop { x, y } = el.style.position
    {
        if let Some(track) = motions.get_mut(&**key) {
            track.motion = motion;
            track.tx = x;
            track.ty = y;
            track.generation = generation;
        } else {
            motions.insert(
                key.to_string(),
                MotionTrack {
                    motion,
                    x,
                    vx: 0.0,
                    y,
                    vy: 0.0,
                    tx: x,
                    ty: y,
                    generation,
                },
            );
        }
    }
}
