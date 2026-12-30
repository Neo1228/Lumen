use std::cell::Cell;

use pulldown_cmark::{Options, Parser};

use super::*;

thread_local! {
    static EVENTS: Cell<usize> = const { Cell::new(0) };
}

/// Every pass over a text while its list breaks are found.
pub(super) fn count_events(source: &str) {
    let events = Parser::new_ext(source, Options::ENABLE_TABLES).count();
    EVENTS.with(|total| total.set(total.get() + events));
}

#[test]
fn front_matter_is_split_only_when_closed_at_the_top() {
    let cases = [
        ("---\ntitle: a\n---\n# Hi\n", Some(("title: a", "# Hi\n"))),
        ("---\r\ntitle: a\r\n---\r\nbody", Some(("title: a", "body"))),
        ("---\n---\nbody", Some(("", "body"))),
        ("---\ntitle: a\n...\nbody", Some(("title: a", "body"))),
        ("---\ntitle: a\nno end", None),
        ("# Title\n---\nx\n---\n", None),
        ("----\nx\n---\n", None),
    ];
    for (text, want) in cases {
        assert_eq!(split_front_matter(text), want, "{text:?}");
    }
}

#[test]
fn adversarial_inline_lines_stay_linear() {
    let n = 100_000;
    let started = std::time::Instant::now();
    // Each of these reread the line, or a long target, once per marker.
    for line in [
        "[a](".repeat(n),
        "a* ".repeat(n),
        format!("{}x{}", "*a ".repeat(n), " b*".repeat(n)),
        format!("{}{}", "*a ".repeat(n), "a**a ".repeat(n)),
        format!("{}{}", "_a ".repeat(n), "b* ".repeat(n)),
        format!("[{}]({})", "x".repeat(n), "y".repeat(n)),
    ] {
        assert!(!inline_spans(&line).is_empty());
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(60),
        "took {:?}",
        started.elapsed()
    );
    let nested = inline_spans("*a *b c* d* [e](f) [g](h [i](");
    let text: String = nested.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(text, "a b c d e [g](h [i](");
}

fn item(depth: u8, number: Option<usize>, text: &str) -> ListItem {
    ListItem {
        depth,
        number,
        text: text.into(),
    }
}

fn code(lang: &str, source: &str) -> Block {
    Block::Code {
        lang: lang.into(),
        source: source.into(),
    }
}

fn paragraph(text: &str) -> Block {
    Block::Paragraph(text.into())
}

#[test]
fn a_longer_fence_holds_a_shorter_one() {
    assert_eq!(
        parse_blocks("````md\n```rust\nfn a() {}\n```\n````\nafter"),
        [code("md", "```rust\nfn a() {}\n```"), paragraph("after")]
    );
}

#[test]
fn tildes_fence_code() {
    assert_eq!(
        parse_blocks("~~~sh\n```\nls\n~~~\n\n~~~\r\nopen\r\nto the end"),
        [code("sh", "```\nls"), code("", "open\nto the end")]
    );
}

#[test]
fn nested_lists_keep_their_depth_and_numbers() {
    assert_eq!(
        parse_blocks("- a\n  1. b\n  2. c\n     - d\n- e"),
        [Block::List(vec![
            item(0, None, "a"),
            item(1, Some(1), "b"),
            item(1, Some(2), "c"),
            item(2, None, "d"),
            item(0, None, "e"),
        ])]
    );
    assert_eq!(
        parse_blocks("1. run\n\n   ```sh\n   ls\n   ```\n2. read"),
        [
            Block::List(vec![item(0, Some(1), "run")]),
            code("sh", "ls"),
            Block::List(vec![item(0, Some(2), "read")]),
        ]
    );
}

#[test]
fn ordered_lists_parse_with_their_start_number() {
    assert_eq!(
        parse_blocks("1. one\n2. two\n\n3) three"),
        [
            Block::List(vec![item(0, Some(1), "one"), item(0, Some(2), "two")]),
            Block::List(vec![item(0, Some(3), "three")]),
        ]
    );
    assert_eq!(
        parse_blocks("intro\n7. seven"),
        [
            paragraph("intro"),
            Block::List(vec![item(0, Some(7), "seven")])
        ]
    );
    // A year or version is not a list item.
    assert_eq!(parse_blocks("2024 was long"), [paragraph("2024 was long")]);
}

#[test]
fn what_a_reply_does_not_mean_as_markup_stays_text() {
    assert_eq!(parse_blocks("text\n---"), [paragraph("text ---")]);
    assert_eq!(
        parse_blocks("<div>\n<b>x</b>\n</div>"),
        [paragraph("<div> <b>x</b> </div>")]
    );
    assert_eq!(
        parse_blocks("[a]: https://docs.invalid"),
        [paragraph("[a]: https://docs.invalid")]
    );
    assert_eq!(
        parse_blocks("| a |\n|---|\n| 1 |\nnext"),
        [
            Block::Table {
                headers: vec!["a".into()],
                rows: vec![vec!["1".into()]],
            },
            paragraph("next")
        ]
    );
}

#[test]
fn emphasis_closes_against_korean_text() {
    for (line, bold) in [
        ("**강조**는 필요합니다", "강조"),
        ("이것은**강조**입니다", "강조"),
        ("**\"따옴표\"**는 남습니다", "\"따옴표\""),
        ("**함수(function)**를 씁니다", "함수(function)"),
        ("값은**(필수)**입니다", "(필수)"),
    ] {
        let found: Vec<String> = inline_spans(line)
            .into_iter()
            .filter(|span| span.bold)
            .map(|span| span.text)
            .collect();
        assert_eq!(found, [bold], "{line}");
    }
}

#[test]
fn links_become_labelled_spans_with_a_target() {
    let spans = inline_spans("see [the notes](https://docs.invalid/a) now");
    let texts: Vec<_> = spans
        .iter()
        .map(|s| (s.text.as_str(), s.link.as_deref()))
        .collect();
    assert_eq!(
        texts,
        [
            ("see ", None),
            ("the notes", Some("https://docs.invalid/a")),
            (" now", None)
        ]
    );
    let code = inline_spans("[`Cargo.toml`](Cargo.toml:3)");
    assert!(code[0].mono && code[0].text == "Cargo.toml");
    let bold = inline_spans("[**go**](src/a.rs)");
    assert!(bold[0].bold && bold[0].link.as_deref() == Some("src/a.rs"));
}

#[test]
fn brackets_that_are_not_links_stay_literal() {
    for text in [
        "a[0](b)",
        "[x] (y)",
        "[](u)",
        "[x]()",
        "[a [b]](u)",
        "[x](a b)",
        "[open",
    ] {
        let joined = inline_plain(text);
        assert_eq!(joined, text, "{text}");
        assert!(
            inline_spans(text).iter().all(|s| s.link.is_none()),
            "{text}"
        );
    }
}

fn plain(text: &str) -> Vec<(String, bool, bool, bool)> {
    inline_spans(text)
        .into_iter()
        .map(|s| (s.text, s.mono, s.bold, s.italic))
        .collect()
}

#[test]
fn underscore_and_star_italics() {
    assert_eq!(plain("_Stopped_"), [("Stopped".into(), false, false, true)]);
    assert_eq!(
        plain("a *b* c"),
        [
            ("a ".into(), false, false, false),
            ("b".into(), false, false, true),
            (" c".into(), false, false, false)
        ]
    );
}

#[test]
fn nested_and_code_emphasis() {
    assert_eq!(plain("***both***"), [("both".into(), false, true, true)]);
    assert_eq!(
        plain("**a _b_ c**"),
        [
            ("a ".into(), false, true, false),
            ("b".into(), false, true, true),
            (" c".into(), false, true, false)
        ]
    );
    assert_eq!(
        plain("`a_b_` _x_"),
        [
            ("a_b_".into(), true, false, false),
            (" ".into(), false, false, false),
            ("x".into(), false, false, true)
        ]
    );
}

#[test]
fn parses_quotes_and_tables() {
    let blocks = parse_blocks(
        "> quoted **text**\n\n| Name | Value |\n| --- | ---: |\n| a | 1 |\n| b | 2 |\n",
    );
    assert!(matches!(&blocks[0], Block::Quote(text) if text == "quoted **text**"));
    assert!(
        matches!(&blocks[1], Block::Table { headers, rows } if headers.len() == 2 && rows.len() == 2)
    );
}

#[test]
fn randomized_markdown_never_panics_and_stays_fast() {
    let alphabet: Vec<char> = "#`*_-+>|.:[]() 1\n\t~é日本語\\".chars().collect();
    let mut state = 0x0bad_5eed_1234_9876_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let started = std::time::Instant::now();
    for _ in 0..1_500 {
        let len = (next() % 180) as usize;
        let input: String = (0..len)
            .map(|_| alphabet[(next() as usize) % alphabet.len()])
            .collect();
        let blocks = parse_blocks(&input);
        let (_text, starts) = plain_message(&blocks);
        assert_eq!(starts.len(), blocks.len());
        let _ = inline_spans(&input);
        let _ = inline_plain(&input);
    }
    // Emphatic delimiter runs with no opener stay bounded.
    let adversarial = "a* ".repeat(500);
    let _ = inline_spans(&adversarial);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "markdown parser took {:?}",
        started.elapsed()
    );
}

#[test]
fn alternating_list_delimiters_parse_in_linear_work() {
    let lines = |count: usize| {
        (0..count)
            .map(|at| format!("{}{} a\n", at + 5, if at % 2 == 0 { '.' } else { ')' }))
            .collect::<String>()
    };
    let parse = |count: usize| {
        EVENTS.with(|total| total.set(0));
        let blocks = parse_blocks(&lines(count));
        (blocks, EVENTS.with(Cell::get))
    };
    let (_, half) = parse(2_500);
    let (blocks, full) = parse(5_000);
    let want: Vec<Block> = (0..5_000)
        .map(|at| Block::List(vec![item(0, Some(at + 5), "a")]))
        .collect();
    assert_eq!(blocks, want);
    assert!(full <= half * 2 + 10, "{half} then {full}");
    // The same with a plain line under each item.
    let text = "intro\n5. a\nmore\n6) b\nmore\n7. c";
    assert_eq!(
        parse_blocks(text),
        [
            paragraph("intro"),
            Block::List(vec![item(0, Some(5), "a more")]),
            Block::List(vec![item(0, Some(6), "b more")]),
            Block::List(vec![item(0, Some(7), "c")]),
        ]
    );
}

#[test]
fn an_arriving_line_leaves_the_list_and_the_link_definition_above_alone() {
    let list = |number| ListItem {
        depth: 0,
        number,
        text: "seven".to_owned(),
    };
    // A lone `-` underlines the lines above it until the rest of its line is there.
    assert_eq!(
        parse_blocks("intro\n7. seven\n-")[..2],
        [
            Block::Paragraph("intro".to_owned()),
            Block::List(vec![list(Some(7))])
        ]
    );
    // A definition right after a list still shows, with what follows it.
    assert_eq!(
        parse_blocks("- seven\n\n[a]: https://docs.invalid\nmore\n"),
        [
            Block::List(vec![list(None)]),
            Block::Paragraph("[a]: https://docs.invalid".to_owned()),
            Block::Paragraph("more".to_owned()),
        ]
    );
    for text in [
        "intro\n7. seven\n-",
        "[a]: https://docs.invalid\n-\n",
        "[a]: https://docs.invalid\n7. \n",
        "-\n\n[a]: https://docs.invalid\n===\n",
    ] {
        let (head, tail) = text.split_at(closed_bytes(text));
        let mut parts = parse_blocks(head);
        parts.extend(parse_blocks(tail));
        assert_eq!(parts, parse_blocks(text), "{text:?}");
    }
}
