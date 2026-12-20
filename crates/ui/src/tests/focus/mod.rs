#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::bool_assert_comparison,
    clippy::default_constructed_unit_structs,
    reason = "tests unwrap and compare booleans literally"
)]

use crate::el::{El, col, el};
use crate::geometry::Color;
use crate::runtime::{Cx, Env, Runtime};
use crate::scene::Scene;

mod app;
mod keys;
mod layers;
mod ring;
