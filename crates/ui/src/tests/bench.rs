//! `#[ignore]`d timing probes: `cargo test -p lumen-ui --release ui_bench -- --ignored --nocapture`.
//! Allocation counts need a counting allocator (unsafe): see `scripts/alloc_probe.sh`.

#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    reason = "benches print their timings and tests unwrap on purpose"
)]

use std::time::Instant;

use crate::el::{El, col, row};
use crate::geometry::Color;
use crate::runtime::{Cx, Env, Runtime};
use crate::scene::{Scene, build_scene};
use crate::theme::Theme;

const ROWS: usize = 5_000;

fn rows_view(_: &(), _: &mut Cx<()>) -> El {
    let mut list = col();
    for i in 0..ROWS {
        list = list.child(
            row()
                .key(format!("row.{i}"))
                .role("button")
                .label(format!("Row number {i}"))
                .size_px(380.0, 20.0)
                .on_press::<()>(|_| {})
                .child(El::text(
                    format!("Row number {i}"),
                    13.0,
                    Color::rgb(200, 200, 200),
                )),
        );
    }
    list
}

#[test]
#[ignore = "timing probe"]
fn ui_bench_scene_rebuild_with_keyed_hits() {
    let tree = rows_view(&(), &mut Cx::new(Theme::dark()));
    let t = Instant::now();
    for _ in 0..20 {
        std::hint::black_box(build_scene(&tree, 400.0, 600.0));
    }
    println!(
        "build_scene, {ROWS} keyed rows: {:?}/build",
        t.elapsed() / 20
    );

    let mut runtime = Runtime::new((), rows_view, (400.0, 600.0), Env::default());
    runtime.frame(0.016);
    let t = Instant::now();
    for i in 0..50 {
        runtime.resize(400.0 + (i % 2) as f32, 600.0);
        runtime.frame(0.016);
    }
    println!(
        "Runtime resize + frame (scene rebuild): {:?}/frame",
        t.elapsed() / 50
    );

    let mut scaled = Scene::default();
    let t = Instant::now();
    for _ in 0..50 {
        runtime.scene().scaled_into(2.0, &mut scaled);
    }
    println!("scaled_into 2x with hits: {:?}/call", t.elapsed() / 50);
}
