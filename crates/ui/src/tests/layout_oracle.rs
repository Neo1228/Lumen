//! The flow layout of trees that use only `Fixed`/`Grow`/`Auto` sizes (every
//! existing view) must stay exactly what it was before percent sizes, limits,
//! aspect ratios, wrapping and anchoring were added. `oracle` is a faithful
//! copy of the previous algorithm; random trees are laid out by both.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::el::{El, NodeKind};
use crate::geometry::{Align, Color, Direction, Edges, Justify, Position, Rect, Size};
use crate::layout::intrinsic_size;
use crate::scene::build_scene;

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

    fn pick(&mut self) -> f32 {
        self.below(90) as f32
    }
}

fn size(rng: &mut Rng) -> Size {
    match rng.below(4) {
        0 => Size::Auto,
        1 => Size::Fixed(rng.pick()),
        2 => Size::Grow(1.0 + rng.below(3) as f32),
        _ => Size::Grow(0.0),
    }
}

fn random_tree(rng: &mut Rng, depth: u32, counter: &mut u32) -> El {
    *counter += 1;
    let key = format!("n{counter}");
    let leaf = depth == 0 || rng.below(4) == 0;
    let mut el = if leaf {
        match rng.below(3) {
            0 => El::text("some text\nwith two lines", 12.0, Color::rgb(1, 2, 3)),
            1 => El::icon("<svg/>", 16.0, Color::rgb(1, 2, 3)),
            _ => El::divider(),
        }
    } else if rng.below(2) == 0 {
        El::row()
    } else {
        El::column()
    };
    el = el.key(key);
    if rng.below(2) == 0 {
        el = el.width(size(rng));
    }
    if rng.below(2) == 0 {
        el = el.height(size(rng));
    }
    if !leaf {
        el = el
            .gap(rng.below(8) as f32)
            .padding(Edges::xy(rng.below(6) as f32, rng.below(6) as f32))
            .align([Align::Start, Align::Center, Align::End][rng.below(3) as usize])
            .justify([Justify::Start, Justify::Center, Justify::End][rng.below(3) as usize]);
        for _ in 0..rng.below(5) {
            let mut child = random_tree(rng, depth - 1, counter);
            match rng.below(8) {
                0 => child = child.absolute(rng.pick(), rng.pick()),
                1 => child = child.backdrop(rng.pick(), rng.pick()),
                _ => {}
            }
            el = el.child(child);
        }
    }
    el
}

/// The previous layout algorithm: keyed rects only.
fn oracle(el: &El, rect: Rect, out: &mut Vec<(String, Rect)>) {
    if let Some(key) = &el.key {
        out.push((key.to_string(), rect));
    }
    if !matches!(el.kind, NodeKind::Container | NodeKind::AccessTree(_)) {
        return;
    }
    let inner = rect.inset(el.style.padding);
    let positioned = |child: &El, x: f32, y: f32| {
        let intrinsic = if matches!(child.style.width, Size::Auto)
            || matches!(child.style.height, Size::Auto)
        {
            intrinsic_size(child)
        } else {
            (0.0, 0.0)
        };
        let pick = |spec: Size, available: f32, natural: f32| match spec {
            Size::Fixed(v) => v.max(0.0),
            Size::Grow(_) => available.max(0.0),
            _ => natural.max(0.0),
        };
        Rect::new(
            inner.x + x,
            inner.y + y,
            pick(child.style.width, inner.w, intrinsic.0),
            pick(child.style.height, inner.h, intrinsic.1),
        )
    };
    let row = el.style.direction == Direction::Row;
    for child in &el.children {
        if let Position::Backdrop { x, y } = child.style.position {
            oracle(child, positioned(child, x, y), out);
        }
    }
    let flow = |c: &&El| matches!(c.style.position, Position::Flow);
    let flow_count = el.children.iter().filter(flow).count();
    let gap_total = el.style.gap * flow_count.saturating_sub(1) as f32;
    let main_available = (if row { inner.w } else { inner.h }) - gap_total;
    let (mut fixed_sum, mut grow_sum) = (0.0_f32, 0.0_f32);
    for child in el.children.iter().filter(flow) {
        match if row {
            child.style.width
        } else {
            child.style.height
        } {
            Size::Fixed(v) => fixed_sum += v.max(0.0),
            Size::Grow(w) => grow_sum += w.max(0.0),
            _ => {
                let i = intrinsic_size(child);
                fixed_sum += if row { i.0 } else { i.1 };
            }
        }
    }
    let remaining = (main_available - fixed_sum).max(0.0);
    let justify_offset = if grow_sum > 0.0 {
        0.0
    } else {
        match el.style.justify {
            Justify::Start => 0.0,
            Justify::Center => remaining * 0.5,
            Justify::End => remaining,
        }
    };
    let mut cursor = (if row { inner.x } else { inner.y }) + justify_offset;
    for child in el.children.iter().filter(flow) {
        let (main_spec, cross_spec) = if row {
            (child.style.width, child.style.height)
        } else {
            (child.style.height, child.style.width)
        };
        let intrinsic = if matches!(main_spec, Size::Auto) || matches!(cross_spec, Size::Auto) {
            intrinsic_size(child)
        } else {
            (0.0, 0.0)
        };
        let main = match main_spec {
            Size::Fixed(v) => v.max(0.0),
            Size::Grow(w) if grow_sum > 0.0 => remaining * (w.max(0.0) / grow_sum),
            Size::Grow(_) => 0.0,
            _ => {
                if row {
                    intrinsic.0
                } else {
                    intrinsic.1
                }
            }
        };
        let cross_available = (if row { inner.h } else { inner.w }).max(0.0);
        let cross = match cross_spec {
            Size::Fixed(v) => v.max(0.0).min(cross_available),
            Size::Grow(_) => cross_available,
            _ => (if row { intrinsic.1 } else { intrinsic.0 }).min(cross_available),
        };
        let offset = match el.style.align {
            Align::Start => 0.0,
            Align::Center => ((cross_available - cross) * 0.5).max(0.0),
            Align::End => (cross_available - cross).max(0.0),
        };
        let child_rect = if row {
            Rect::new(cursor, inner.y + offset, main, cross)
        } else {
            Rect::new(inner.x + offset, cursor, cross, main)
        };
        oracle(child, child_rect, out);
        cursor += main + el.style.gap;
    }
    for child in &el.children {
        if let Position::Absolute { x, y } = child.style.position {
            oracle(child, positioned(child, x, y), out);
        }
    }
}

#[test]
fn fixed_grow_auto_trees_lay_out_exactly_as_before() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut compared = 0_usize;
    for round in 0..2000 {
        let mut counter = 0;
        let tree = random_tree(&mut rng, 5, &mut counter)
            .size_px(300.0, 220.0)
            .key("root");
        let scene = build_scene(&tree, 300.0, 220.0);
        let mut expected = Vec::new();
        oracle(&tree, Rect::new(0.0, 0.0, 300.0, 220.0), &mut expected);
        for (key, want) in expected {
            // Hit targets exist for keyed elements with a non-empty (clipped) box.
            let Some(hit) = scene
                .hits
                .iter()
                .find(|h| h.key.as_deref() == Some(key.as_str()))
            else {
                assert!(
                    want.w <= 0.0 || want.h <= 0.0,
                    "round {round}: {key} missing for {want:?}"
                );
                continue;
            };
            let got = hit.shape;
            for (name, a, b) in [
                ("x", got.x, want.x),
                ("y", got.y, want.y),
                ("w", got.w, want.w),
                ("h", got.h, want.h),
            ] {
                assert!(a == b, "round {round}: {key}.{name} = {a}, before: {b}");
            }
            compared += 1;
        }
    }
    assert!(compared > 4000, "{compared} rects compared");
}
