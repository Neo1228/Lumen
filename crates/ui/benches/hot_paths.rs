//! One full frame (view, layout, scene) of a large list.

#[path = "../../lumen-core/benches/common/mod.rs"]
mod common;

use common::case;
use lumen_ui::{Cx, El, Env, Runtime, col, row, text};

struct State {
    rows: usize,
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    col().children((0..state.rows).map(|i| {
        row()
            .gap(8.0)
            .child(text(format!("item {i}")))
            .child(text("a second label on the same row"))
    }))
}

/// Cards in auto-sized containers, the shape of a transcript: a container's natural size walks its
/// whole subtree, so nesting costs more than the flat list.
fn nested_view(state: &State, _: &mut Cx<State>) -> El {
    col().children((0..state.rows).map(|i| {
        let body = col().gap(4.0).children((0..4).map(|line| {
            row()
                .gap(6.0)
                .child(text(format!("line {line} of message {i}:")))
                .child(text("the same words wrap the card in every message"))
        }));
        row()
            .gap(8.0)
            .child(col().child(text("you")))
            .child(col().child(col().child(body)))
    }))
}

fn main() {
    let mut runtime = Runtime::new(
        State { rows: 200 },
        nested_view,
        (1512.0, 948.0),
        Env::default(),
    );
    case("ui/frame_nested_200_cards", || {
        let _ = runtime.state_mut();
        runtime.frame(0.016)
    });

    for (name, rows) in [
        ("ui/frame_list_1k_rows", 1_000),
        ("ui/frame_list_10k_rows", 10_000),
    ] {
        let mut runtime = Runtime::new(State { rows }, view, (1512.0, 948.0), Env::default());
        case(name, || {
            // `state_mut` marks the view dirty, so the frame rebuilds and lays out the tree.
            let _ = runtime.state_mut();
            runtime.frame(0.016)
        });
    }
}
