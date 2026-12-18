//! TextField model tests, one file per concern.

use super::wrap::{Line, layout};
use super::*;

const FAMILY: &str = "👨‍👩‍👧‍👦";
const FLAG: &str = "🇰🇷";
const KO_SYLLABLE: &str = "한";
const KO_JAMO: &str = "\u{1112}\u{1161}\u{11ab}"; // ᄒ + ᅡ + ᆫ = one syllable cluster
const E_ACUTE: &str = "e\u{301}";

fn field(text: &str) -> TextField {
    TextField::with_text(Lines::Multi, text)
}

/// Raw text (CRLF kept, as a loaded file) with the caret at `caret`.
fn field_at(text: &str, caret: usize) -> TextField {
    let mut f = TextField::new(Lines::Multi);
    f.swap_in(text.to_owned(), caret);
    f
}

/// Every offset a caret may rest on in `text`.
fn stops(text: &str) -> Vec<usize> {
    let mut v: Vec<usize> = text.grapheme_indices_for_test();
    v.push(text.len());
    v
}

trait Stops {
    fn grapheme_indices_for_test(&self) -> Vec<usize>;
}

impl Stops for str {
    fn grapheme_indices_for_test(&self) -> Vec<usize> {
        unicode_segmentation::UnicodeSegmentation::grapheme_indices(self, true)
            .map(|(at, _)| at)
            .collect()
    }
}

mod editing;
mod graphemes;
mod movement;
mod text_models;
