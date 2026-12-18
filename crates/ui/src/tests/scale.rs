//! Large scenes: correctness at 100k nodes, plus `#[ignore]`d timing probes
//! (`cargo test -p lumen-ui --release scale_bench -- --ignored --nocapture`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    reason = "benches print their timings and tests unwrap on purpose"
)]

use std::time::Instant;

use crate::el::{El, col, row, text};
use crate::geometry::{Color, Size};
use crate::runtime::{Cx, Env, Runtime};
use crate::scene::build_scene;

const ROWS: usize = 50_000;
const ROW_H: f32 = 20.0;

/// `ROWS` pressable keyed rows, each with a text child: 100k nodes, 50k hits.
fn rows_view(_: &(), _: &mut Cx<()>) -> El {
    let mut list = col()
        .key("list")
        .size(Size::Fixed(400.0), Size::Fixed(ROW_H * ROWS as f32));
    for i in 0..ROWS {
        list = list.child(
            row()
                .key(format!("row.{i}"))
                .size(Size::Fixed(400.0), Size::Fixed(ROW_H))
                .fill(Color::rgb(10, 10, 10))
                .on_press(|_: &mut ()| {})
                .child(text(format!("row {i}"))),
        );
    }
    list
}

#[test]
fn hundred_thousand_nodes_build_and_hit_test() {
    let tree = rows_view(&(), &mut Cx::new(crate::theme::Theme::dark()));
    let scene = build_scene(&tree, 400.0, 600.0);
    assert_eq!(scene.texts.len(), ROWS);
    assert_eq!(scene.hits.len(), ROWS + 1);

    let mut runtime = Runtime::new((), rows_view, (400.0, 600.0), Env::default());
    runtime.frame(0.016);
    // Row i spans y in [i*20, i*20+20); the topmost hit under (10, y) is that row.
    for i in [0_usize, 1, 777, ROWS / 2, ROWS - 1] {
        let hit = runtime.hit_at(10.0, i as f32 * ROW_H + 5.0).unwrap();
        assert_eq!(hit.key.as_deref(), Some(format!("row.{i}").as_str()));
    }
    assert_eq!(runtime.hit_at(10.0, ROWS as f32 * ROW_H + 50.0), None);
    assert!(runtime.pointer_move(10.0, 5.0));
    assert_eq!(runtime.hovered(), Some("row.0"));
}

#[test]
#[ignore = "timing probe"]
fn scale_bench() {
    let t = Instant::now();
    let mut runtime = Runtime::new((), rows_view, (400.0, 600.0), Env::default());
    println!("100k nodes: Runtime::new {:?}", t.elapsed());
    let t = Instant::now();
    runtime.mark_dirty();
    runtime.frame(0.016);
    println!("100k nodes: dirty frame {:?}", t.elapsed());
    let t = Instant::now();
    let mut changed = 0;
    for i in 0..200_u32 {
        // Spread over the list: scans stop earlier or later depending on where the pointer is.
        let y = (i as f32 * 4_999.0) % (ROWS as f32 * ROW_H);
        changed += usize::from(runtime.pointer_move(10.0, y));
    }
    println!(
        "100k nodes: 200 pointer moves {:?} ({changed} changed)",
        t.elapsed()
    );
    let t = Instant::now();
    for _ in 0..50 {
        runtime.pointer_move(10.0, 5.0);
        runtime.pointer_move(10.0, 25.0);
    }
    println!("100k nodes: 100 hover flips {:?}", t.elapsed());
    let t = Instant::now();
    let probes = 200;
    for i in 0..probes {
        let y = (i as f32 * 4_999.0) % (ROWS as f32 * ROW_H);
        runtime.hit_at(10.0, y);
    }
    println!("100k nodes: {probes} hit_at {:?}", t.elapsed());
}
