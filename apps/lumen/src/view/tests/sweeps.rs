//! The three whole-catalogue scene sweeps (fit audit, accessibility contract, robustness
//! dimensions), each dealt round-robin into shards so a long scene table never turns into one slow
//! test. Every scene, base or owner-added, belongs to exactly one shard of each sweep, so adding a
//! scene needs no edit here. (Determinism shards live in `determinism.rs`.)

use super::a11y::contract_chunk;
use super::fit_audit::chunk_test;
use super::frames::frames_sweep;
use super::robustness::dimensions_sweep;

/// Scene names `shard`, `shard + count`, ... of the whole catalogue.
fn shard(shard: usize, count: usize) -> Vec<&'static str> {
    crate::state::scenes()
        .iter()
        .skip(shard)
        .step_by(count)
        .map(|(name, _)| *name)
        .collect()
}

macro_rules! sweep_shards {
    ($($fit:ident, $a11y:ident, $dims:ident, $frames:ident => $index:literal),* $(,)?) => {
        $(
            #[test]
            fn $fit() {
                chunk_test(&shard($index, 12));
            }

            #[test]
            fn $a11y() {
                assert!(contract_chunk(&shard($index, 12)) > 0, "no interactive nodes");
            }

            #[test]
            fn $dims() {
                dimensions_sweep(&shard($index, 12));
            }
            #[test]
            fn $frames() {
                let _ = frames_sweep(&shard($index, 12));
            }
        )*
    };
}

sweep_shards!(
    fit_0, a11y_0, dims_0, frames_0 => 0,
    fit_1, a11y_1, dims_1, frames_1 => 1,
    fit_2, a11y_2, dims_2, frames_2 => 2,
    fit_3, a11y_3, dims_3, frames_3 => 3,
    fit_4, a11y_4, dims_4, frames_4 => 4,
    fit_5, a11y_5, dims_5, frames_5 => 5,
    fit_6, a11y_6, dims_6, frames_6 => 6,
    fit_7, a11y_7, dims_7, frames_7 => 7,
    fit_8, a11y_8, dims_8, frames_8 => 8,
    fit_9, a11y_9, dims_9, frames_9 => 9,
    fit_10, a11y_10, dims_10, frames_10 => 10,
    fit_11, a11y_11, dims_11, frames_11 => 11,
);
