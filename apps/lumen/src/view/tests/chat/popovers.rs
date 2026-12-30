//! Chat surface polish: markdown links, the slash popover and the todo panel's lane.

use super::super::*;
use crate::view::chat::inline::explode_links;

#[test]
fn a_link_label_wraps_into_complete_links() {
    assert_eq!(
        &*explode_links("see [the retry notes](https://docs.invalid/r) now"),
        "see [the](https://docs.invalid/r) [retry](https://docs.invalid/r) [notes](https://docs.invalid/r) now"
    );
    assert_eq!(&*explode_links("plain text"), "plain text");
    assert_eq!(&*explode_links("[one](a.rs)"), "[one](a.rs)");
    assert_eq!(&*explode_links("[a [b](c)"), "[a [b](c)");
}

#[test]
fn every_wrapped_line_of_a_link_keeps_its_target() {
    let text =
        "Read [the long retry policy notes for the stream client](https://docs.invalid/r) first.";
    let lines = wrap_inline_to_width(text, 13.0, 120.0, 140.0);
    assert!(lines.len() > 2, "{lines:?}");
    let mut labelled: Vec<String> = Vec::new();
    for line in &lines {
        for span in inline_spans(line) {
            match span.link.as_deref() {
                Some(target) => {
                    assert_eq!(target, "https://docs.invalid/r");
                    labelled.push(span.text.trim().to_owned());
                }
                None => assert!(!span.text.contains("]("), "raw link syntax on {line:?}"),
            }
        }
    }
    assert_eq!(
        labelled.join(" ").split_whitespace().collect::<Vec<_>>(),
        [
            "the", "long", "retry", "policy", "notes", "for", "the", "stream", "client"
        ]
    );
}
