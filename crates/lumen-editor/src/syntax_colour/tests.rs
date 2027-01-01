use super::*;

const AMPLE: Limit = Limit {
    work: u64::MAX,
    time: Duration::from_secs(60),
};

/// Feed `text` in `chunks` pieces as a live stream, then once more as the finished block.
fn stream(grammar: Grammar, text: &str, chunks: usize) -> Highlighter {
    let mut out = Highlighter::new(grammar).unwrap();
    let mut cuts: Vec<usize> = (1..=chunks).map(|i| text.len() * i / chunks).collect();
    for cut in &mut cuts {
        while !text.is_char_boundary(*cut) {
            *cut += 1;
        }
    }
    for cut in cuts {
        out.update(&text[..cut], true, AMPLE);
    }
    out.update(text, false, AMPLE);
    out
}

fn tokens(h: &Highlighter, line: usize) -> Vec<(String, Token)> {
    let text = h.parsed().split('\n').nth(line).unwrap();
    let (runs, _) = h.line(line).unwrap();
    runs.iter()
        .map(|r| (text[r.start as usize..r.end as usize].to_owned(), r.token))
        .collect()
}

fn has(h: &Highlighter, line: usize, part: &str, token: Token) -> bool {
    tokens(h, line)
        .iter()
        .any(|(text, t)| text.contains(part) && *t == token)
}

/// `lines` lines of ordinary code for `grammar`, wrapped in the shapes that stay open while a
/// block streams.
fn corpus(grammar: Grammar, lines: usize) -> String {
    let (open, body, close) = match grammar {
        Grammar::Rust => (
            "fn main() {\n",
            "    let value_{i} = call(\"text {i}\", {i}); // note\n",
            "}\n",
        ),
        Grammar::TypeScript | Grammar::Tsx => (
            "function main() {\n",
            "    const value{i} = call(`text ${i}`, {i}); // note\n",
            "}\n",
        ),
        Grammar::Python => (
            "def main():\n",
            "    value_{i} = call(f\"text {i}\", {i})  # note\n",
            "\n",
        ),
        Grammar::Go => (
            "func main() {\n",
            "    value{i} := call(\"text {i}\", {i}) // note\n",
            "}\n",
        ),
    };
    let mut out = open.to_owned();
    for i in 0..lines {
        out.push_str(&body.replace("{i}", &i.to_string()));
    }
    out.push_str(close);
    out
}

/// A block of long unclosed constructs: the worst case for reparsing.
fn open_string(grammar: Grammar, lines: usize) -> String {
    let mut out = match grammar {
        Grammar::Rust => "let s = \"".to_owned(),
        Grammar::TypeScript | Grammar::Tsx => "const s = `".to_owned(),
        Grammar::Python => "s = \"\"\"".to_owned(),
        Grammar::Go => "s := `".to_owned(),
    };
    for i in 0..lines {
        out.push_str(&format!("words of line {i} that go on\n"));
    }
    out
}

/// One expression nested as deep as it is long, about 48 bytes a line.
fn deep(grammar: Grammar, lines: usize) -> String {
    let start = match grammar {
        Grammar::Rust => "let x = a",
        Grammar::TypeScript | Grammar::Tsx => "const x = a",
        Grammar::Python => "x = a",
        Grammar::Go => "x := a",
    };
    format!("{start}{}", "+a".repeat(lines * 24))
}

/// Lines in the small block of the growth test, and how many times more the large one has.
const SMALL: usize = 500;
const FACTOR: usize = 8;

#[test]
fn highlighting_work_grows_linearly_with_a_streamed_block() {
    for grammar in Grammar::ALL {
        for make in [corpus as fn(Grammar, usize) -> String, open_string, deep] {
            // One chunk per line, so the number of parses asked for grows with the block.
            let [small, large] = [SMALL, SMALL * FACTOR].map(|lines| {
                let text = make(grammar, lines);
                assert!(text.len() <= MAX_BYTES, "{grammar:?}: {} bytes", text.len());
                let work = stream(grammar, &text, lines).work();
                let per_byte = work as f64 / text.len() as f64;
                println!(
                    "{grammar:?}: {lines} lines, {} bytes, work {work}",
                    text.len()
                );
                // The budget, plus one parse over it and the closing one.
                assert!(
                    per_byte < (WORK_PER_BYTE + 8) as f64,
                    "{grammar:?}: {per_byte:.1} per byte"
                );
                work
            });
            let growth = large as f64 / small as f64;
            assert!(
                growth < 1.5 * FACTOR as f64,
                "{grammar:?} grew {growth:.2}x for {FACTOR}x the lines"
            );
        }
    }
}

#[test]
fn chunked_colours_equal_the_colours_of_the_whole_text() {
    for grammar in Grammar::ALL {
        let text = corpus(grammar, 120);
        let streamed = stream(grammar, &text, 97);
        let mut whole = Highlighter::new(grammar).unwrap();
        whole.update(&text, false, AMPLE);
        for line in 0..text.split('\n').count() {
            assert_eq!(
                streamed.line(line),
                whole.line(line),
                "{grammar:?} line {line}"
            );
        }
    }
}

#[test]
fn an_unclosed_string_does_not_colour_the_rest_of_the_block() {
    let mut rust = Highlighter::new(Grammar::Rust).unwrap();
    rust.update("let a = \"open\nfn next() { 1 }\n", false, AMPLE);
    assert!(
        has(&rust, 1, "fn", Token::Keyword),
        "{:?}",
        tokens(&rust, 1)
    );
    rust.update(
        "let a = \"open\nfn next() { 1 }\n\";\nlet b = 2;",
        false,
        AMPLE,
    );
    assert!(
        has(&rust, 1, "fn next", Token::Str),
        "{:?}",
        tokens(&rust, 1)
    );
    assert!(
        has(&rust, 3, "let", Token::Keyword),
        "{:?}",
        tokens(&rust, 3)
    );
}

#[test]
fn long_strings_templates_and_jsx_are_read_as_the_language_reads_them() {
    let mut rust = Highlighter::new(Grammar::Rust).unwrap();
    rust.update("let s = r#\"one\n// not a note\n\"#; // note", false, AMPLE);
    assert!(has(&rust, 1, "// not a note", Token::Str));
    assert!(has(&rust, 2, "// note", Token::Comment));

    let mut ts = Highlighter::new(Grammar::Tsx).unwrap();
    ts.update(
        "const s = `a\n${count} b`;\nreturn <List items={items}>text</List>;",
        false,
        AMPLE,
    );
    assert!(
        has(&ts, 1, "count", Token::Identifier),
        "{:?}",
        tokens(&ts, 1)
    );
    assert!(has(&ts, 1, " b", Token::Str), "{:?}", tokens(&ts, 1));
    assert!(has(&ts, 2, "List", Token::Tag), "{:?}", tokens(&ts, 2));

    let mut py = Highlighter::new(Grammar::Python).unwrap();
    py.update("x = f\"{name}!\"\ny = \"\"\"a\n# not\n\"\"\"", false, AMPLE);
    assert!(
        has(&py, 0, "name", Token::Identifier),
        "{:?}",
        tokens(&py, 0)
    );
    assert!(has(&py, 2, "# not", Token::Str));

    let mut go = Highlighter::new(Grammar::Go).unwrap();
    go.update("s := `a\nfunc`\nfunc f() {}", false, AMPLE);
    assert!(has(&go, 1, "func", Token::Str));
    assert!(has(&go, 2, "f", Token::Function), "{:?}", tokens(&go, 2));
}

/// Shapes that cost far more than their length suggests.
fn hostile() -> Vec<String> {
    vec![
        format!("let x = a{};", "+a".repeat(16 * 1024)),
        format!("let x = {}1{};", "(".repeat(10_000), ")".repeat(10_000)),
        format!("let x = {}", "[".repeat(10_000)),
        format!("let x = {};", "a.b(c, \"d\"), ".repeat(14_000)),
    ]
}

/// `Node::parent` walks down from the root, so asking it of every name in this takes some five
/// thousand million steps: the walk must keep its own ancestors to end within the limit.
#[test]
fn a_very_deep_tree_is_walked_within_the_time_limit() {
    let text = format!("let x = a{};", "+a".repeat(100 * 1024));
    let mut h = Highlighter::new(Grammar::Rust).unwrap();
    let limit = Limit {
        work: u64::MAX,
        time: Duration::from_secs(30),
    };
    assert_eq!(h.update(&text, false, limit), Outcome::Parsed);
    assert!(h.work() < 6 * text.len() as u64, "{}", h.work());
}

#[test]
fn a_walk_of_a_deep_tree_counts_its_steps_and_stays_linear() {
    for text in hostile().iter().filter(|text| !text.ends_with('[')) {
        let mut h = Highlighter::new(Grammar::Rust).unwrap();
        assert_eq!(h.update(text, false, AMPLE), Outcome::Parsed);
        let per_byte = h.work() as f64 / text.len() as f64;
        assert!(per_byte < 6.0, "{per_byte:.1} per byte of {}", text.len());
        assert!(estimated_work(text) > text.len() as u64);
    }
}

#[test]
fn a_parse_over_its_limit_stops_near_it_and_leaves_no_colours() {
    for text in hostile() {
        let mut h = Highlighter::new(Grammar::Rust).unwrap();
        let limit = Limit {
            work: 2_000,
            time: Duration::from_secs(60),
        };
        assert_eq!(h.update(&text, false, limit), Outcome::Overrun);
        // One progress interval and one read over the limit at most.
        assert!(h.work() < 40_000, "{} for {}", h.work(), text.len());
        assert!(h.line(0).is_none() && h.parsed().is_empty());
        let late = Limit {
            work: u64::MAX,
            time: Duration::ZERO,
        };
        assert_eq!(
            h.update(&text, false, late),
            Outcome::Overrun,
            "the deadline"
        );
        // The cancelled parse is not resumed into the next text.
        assert_eq!(h.update("fn f() {}", false, AMPLE), Outcome::Parsed);
        assert!(has(&h, 0, "f", Token::Function), "{:?}", tokens(&h, 0));
    }
}
