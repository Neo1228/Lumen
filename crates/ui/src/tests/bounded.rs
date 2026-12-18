//! Long-run cache bounds: the scripted equivalent of ten minutes of frames with
//! resizes, scene switches, text changes and scrolling input must not grow any
//! retained cache (text measure, layout/scene buffers, text-input state, motion
//! tracks, horizontal scroll offsets).

#![allow(clippy::unwrap_used, reason = "tests unwrap on purpose")]

use std::collections::HashSet;

use lumen_input::{MEASURE_GENERATION_CAP, TextMeasureCache};

use crate::el::{El, col, row};
use crate::geometry::Color;
use crate::runtime::{Cx, Env, Runtime};

const SCENES: usize = 5;
const FRAMES: usize = 36_000; // 60 fps for 10 minutes

#[derive(Default)]
struct State {
    scene: usize,
    tick: u32,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let mut list = col().key(format!("scene.{}", s.scene));
    for i in 0..10 {
        list = list.child(
            row()
                .key(format!("s{}.row.{i}", s.scene))
                .role("button")
                .label(format!("Row {i}"))
                .size_px(380.0, 20.0)
                .on_press::<State>(|_| {})
                .child(El::text(
                    // A few values per scene so the measure cache sees repeats.
                    format!("Scene {} row {i} value {}", s.scene, s.tick % 10),
                    13.0,
                    Color::rgba(200, 200, 200, 255),
                )),
        );
    }
    list = list.child(El::text_input(
        format!("s{}.input", s.scene),
        format!("draft {}", s.tick % 5),
        13.0,
        Color::rgba(220, 220, 220, 255),
    ));
    list.child(
        row()
            .key(format!("s{}.scroll", s.scene))
            .scroll_x()
            .size_px(380.0, 24.0)
            .child(El::text(
                "a long horizontal strip of text to scroll",
                13.0,
                Color::rgba(180, 180, 180, 255),
            )),
    )
}

#[test]
fn ten_minutes_of_frames_resizes_and_scene_switches_keep_every_cache_bounded() {
    // Reset the shared measure cache so the bound is checked from a known start.
    TextMeasureCache::clear();
    TextMeasureCache::reset_stats();
    let mut runtime = Runtime::new(State::default(), view, (800.0, 600.0), Env::default());
    runtime.frame(0.016);
    let mut seen_scenes = HashSet::new();
    let mut max_texts = 0usize;
    let mut max_pool = 0usize;
    let mut max_hits = 0usize;
    for frame in 0..FRAMES {
        // 2 Hz scene switches with completely different key sets.
        if frame % 120 == 0 {
            let scene = (frame / 120) % SCENES;
            seen_scenes.insert(scene);
            runtime.state_mut().scene = scene;
        }
        runtime.state_mut().tick = frame as u32;
        // Resize twice a second across a range of sizes.
        if frame % 30 == 0 {
            let step = (frame / 30) % 5;
            runtime.resize(800.0 + step as f32 * 13.0, 600.0 - step as f32 * 7.0);
        }
        runtime.frame(0.016);
        if frame % 600 == 0 {
            let counts = runtime.cache_counts();
            // Scene buffers and the recycled text pool follow the current tree.
            assert!(counts.texts <= 32, "frame {frame}: {} texts", counts.texts);
            assert!(counts.rects <= 128, "frame {frame}: {} rects", counts.rects);
            assert!(counts.hits <= 32, "frame {frame}: {} hits", counts.hits);
            assert!(
                counts.text_pool <= counts.texts.max(64),
                "frame {frame}: text pool {} for {} texts",
                counts.text_pool,
                counts.texts
            );
            // Per-element state is swept when a scene switch drops its keys.
            assert!(
                counts.motions <= 16,
                "frame {frame}: {} motions",
                counts.motions
            );
            assert_eq!(
                counts.fields, 1,
                "frame {frame}: {} input states",
                counts.fields
            );
            assert!(
                counts.scroll_x <= 8,
                "frame {frame}: {} scroll offsets",
                counts.scroll_x
            );
            assert!(
                counts.focus_stack <= 4,
                "frame {frame}: {} focus layers",
                counts.focus_stack
            );
            max_texts = max_texts.max(counts.texts);
            max_pool = max_pool.max(counts.text_pool);
            max_hits = max_hits.max(counts.hits);
        }
    }
    assert_eq!(seen_scenes.len(), SCENES, "every scene was visited");
    assert_eq!(max_texts, 12);
    assert!(max_pool <= 64);
    assert_eq!(max_hits, 13);

    // The shared text-measure cache drops a generation instead of growing past
    // two generations of distinct keys.
    TextMeasureCache::reset_stats();
    for i in 0..(MEASURE_GENERATION_CAP * 5 / 2) {
        std::hint::black_box(lumen_input::measure_text(
            &format!(
                "unique measured line number {i} with different length {}",
                i % 7
            ),
            13.0,
            false,
            false,
        ));
    }
    let (_, _, entries) = TextMeasureCache::stats();
    assert!(
        entries <= MEASURE_GENERATION_CAP * 2,
        "{entries} measure entries (cap {MEASURE_GENERATION_CAP} x 2)"
    );
    assert!(
        TextMeasureCache::evictions() > 0,
        "the generation cap must have been hit"
    );
}

#[test]
fn unknown_scroll_keys_cannot_grow_the_offset_map_unboundedly() {
    let mut runtime = Runtime::new(State::default(), view, (800.0, 600.0), Env::default());
    runtime.frame(0.016);
    for i in 0..10_000 {
        runtime.set_scroll_x(&format!("ghost.scroll.{i}"), (i % 100) as f32);
    }
    let counts = runtime.cache_counts();
    assert!(
        counts.scroll_x <= 256,
        "{} scroll offsets retained for keys never on screen",
        counts.scroll_x
    );
}

#[test]
fn five_hundred_scene_switches_and_a_hundred_window_sizes_stay_bounded() {
    struct Churn {
        scene: usize,
    }
    fn churn_view(s: &Churn, _: &mut Cx<Churn>) -> El {
        let mut tree = col().key(format!("scene.{}", s.scene));
        for i in 0..6 {
            tree = tree.child(
                row()
                    .key(format!("s{}.row.{i}", s.scene))
                    .size_px(300.0, 18.0)
                    .child(El::text(
                        format!("scene {} row {i}", s.scene),
                        13.0,
                        Color::rgba(200, 200, 200, 255),
                    )),
            );
        }
        tree.child(
            row()
                .key(format!("s{}.strip", s.scene))
                .scroll_x()
                .size_px(300.0, 20.0)
                .child(El::text(
                    "a horizontal strip long enough to scroll",
                    13.0,
                    Color::rgba(180, 180, 180, 255),
                )),
        )
    }
    let mut runtime = Runtime::new(
        Churn { scene: 0 },
        churn_view,
        (800.0, 600.0),
        Env::default(),
    );
    runtime.frame(0.016);
    let mut max = runtime.cache_counts();
    for frame in 0..500 {
        runtime.state_mut().scene = frame;
        if frame % 5 == 0 {
            // 100 distinct window sizes over the run.
            let step = frame / 5;
            runtime.resize(
                800.0 + (step % 25) as f32 * 9.0,
                600.0 - (step % 4) as f32 * 11.0,
            );
        }
        runtime.frame(0.016);
        let counts = runtime.cache_counts();
        assert!(counts.texts <= 16, "frame {frame}: {} texts", counts.texts);
        assert!(counts.rects <= 128, "frame {frame}: {} rects", counts.rects);
        assert!(counts.hits <= 16, "frame {frame}: {} hits", counts.hits);
        assert!(
            counts.text_pool <= counts.texts.max(64),
            "frame {frame}: pool {}",
            counts.text_pool
        );
        assert!(
            counts.motions <= 8,
            "frame {frame}: {} motions",
            counts.motions
        );
        assert_eq!(counts.fields, 0, "frame {frame}: {} fields", counts.fields);
        assert!(
            counts.scroll_x <= 8,
            "frame {frame}: {} scrolls",
            counts.scroll_x
        );
        assert!(
            counts.focus_stack <= 4,
            "frame {frame}: {} focus layers",
            counts.focus_stack
        );
        max.text_pool = max.text_pool.max(counts.text_pool);
        max.motions = max.motions.max(counts.motions);
        max.scroll_x = max.scroll_x.max(counts.scroll_x);
    }
    assert!(max.text_pool <= 64);
    assert!(max.motions <= 8);
    assert!(max.scroll_x <= 8);
}
