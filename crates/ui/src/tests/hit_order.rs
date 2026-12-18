//! The early-exit hit walk must pick exactly what the brute-force
//! "highest layer, then latest in paint order" scan picks.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::geometry::Rect;
use crate::runtime::pointer::topmost_hit;
use crate::scene::HitTarget;

type Filter<'a> = Box<dyn Fn(&HitTarget) -> bool + 'a>;

/// xorshift64*: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn hit(rng: &mut Rng, layers: u64) -> HitTarget {
    let rect = Rect::new(
        rng.below(80) as f32,
        rng.below(80) as f32,
        1.0 + rng.below(60) as f32,
        1.0 + rng.below(60) as f32,
    );
    HitTarget {
        key: Some(format!("k{}", rng.below(30)).into()),
        rect,
        shape: rect,
        radii: [0.0; 4],
        press: rng.below(2) == 0,
        focusable: rng.below(3) == 0,
        role: None,
        label: None,
        checked: None,
        layer: rng.below(layers) as u8,
        clip: None,
        clip_round: None,
        parent: None,
        access: None,
        access_tree: false,
    }
}

fn brute<'a>(hits: &'a [HitTarget], accept: &dyn Fn(&HitTarget) -> bool) -> Option<&'a HitTarget> {
    hits.iter()
        .enumerate()
        .filter(|(_, hit)| accept(hit))
        .max_by_key(|(index, hit)| (hit.layer, *index))
        .map(|(_, hit)| hit)
}

#[test]
fn early_exit_walk_matches_the_brute_force_scan() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for round in 0..300 {
        let layers = 1 + rng.below(4);
        let count = rng.below(120) as usize;
        let hits: Vec<HitTarget> = (0..count).map(|_| hit(&mut rng, layers)).collect();
        let max_layer = hits.iter().map(|hit| hit.layer).max().unwrap_or(0);
        for _ in 0..40 {
            let (x, y) = (rng.below(140) as f32, rng.below(140) as f32);
            let key = format!("k{}", rng.below(30));
            let filters: [(&str, Filter<'_>); 4] = [
                ("any", Box::new(|h| h.rect.contains(x, y))),
                (
                    "interactive",
                    Box::new(|h| (h.press || h.focusable) && h.rect.contains(x, y)),
                ),
                ("press", Box::new(|h| h.press && h.rect.contains(x, y))),
                ("key", Box::new(|h| h.key.as_deref() == Some(key.as_str()))),
            ];
            for (name, accept) in &filters {
                let fast = topmost_hit(&hits, max_layer, accept);
                let slow = brute(&hits, accept);
                // Same element, not just an equal-looking one.
                assert_eq!(
                    fast.map(std::ptr::from_ref),
                    slow.map(std::ptr::from_ref),
                    "round {round}, filter {name}, point ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn a_looser_max_layer_still_finds_the_same_winner() {
    // `hit_max_layer` may only ever be >= the real maximum; the walk must then
    // degrade to a full scan rather than return a lower-layer hit early.
    let mut rng = Rng(7);
    let hits: Vec<HitTarget> = (0..60).map(|_| hit(&mut rng, 3)).collect();
    let accept = |h: &HitTarget| h.rect.contains(30.0, 30.0);
    assert_eq!(
        topmost_hit(&hits, 200, accept).map(std::ptr::from_ref),
        brute(&hits, &accept).map(std::ptr::from_ref)
    );
}
