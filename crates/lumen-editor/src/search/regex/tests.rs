use super::*;

fn compiled(pattern: &str) -> Regex {
    Regex::new(pattern, false).unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

fn find(pattern: &str, text: &str) -> Option<(usize, usize)> {
    Regex::new(pattern, false)
        .ok()?
        .find_at(text, 0)
        .map(|m| (m.start, m.end))
}

#[test]
fn literals_classes_and_anchors() {
    assert_eq!(find("b+c", "aabbbcd"), Some((2, 6)));
    assert_eq!(
        find("^foo$", "x\nfoo\ny"),
        Some((2, 5)),
        "anchors are per line"
    );
    assert_eq!(find("^foo$", "x\r\nfoo\r\ny"), Some((3, 6)));
    assert_eq!(find("[a-c]+", "xxabcabx"), Some((2, 7)));
    assert_eq!(find("[^a-c]+", "abxyc"), Some((2, 4)));
    assert_eq!(find("[[]a]", "x[a]"), Some((1, 4)));
    assert_eq!(find("[[:digit:]]+", "ab12"), Some((2, 4)));
    assert_eq!(find(r"\d{2,3}", "a1 22 3333"), Some((3, 5)));
    assert_eq!(find(r"\bcat\b", "concat cat"), Some((7, 10)));
    assert_eq!(find("a.c", "a\nc abc"), Some((4, 7)), "dot skips newline");
    assert_eq!(find("colou?r", "my color"), Some((3, 8)));
    assert_eq!(find("(?:ab)+", "xababab"), Some((1, 7)));
    assert_eq!(find("{literal}", "a {literal} b"), Some((2, 11)));
    assert_eq!(find(r"\p{Greek}+", "ab αβ"), Some((3, 7)));
}

#[test]
fn alternation_groups_and_lazy_quantifiers() {
    let re = compiled("(a|b)(c+?)");
    let m = re.find_at("xbccc", 0).unwrap_or_else(|| panic!("no match"));
    assert_eq!((m.start, m.end), (1, 3), "lazy takes one c");
    assert_eq!(m.groups, vec![Some((1, 2)), Some((2, 3))]);
    assert_eq!(find("foo|bar|baz", "xx baz"), Some((3, 6)));
}

#[test]
fn find_all_handles_empty_matches_and_limits() {
    let all = compiled("a*").find_all("baab", 100);
    let spans: Vec<_> = all.iter().map(|m| (m.start, m.end)).collect();
    assert_eq!(spans, vec![(0, 0), (1, 3), (3, 3), (4, 4)]);
    assert_eq!(compiled(r"\w+").find_all("a b c d", 2).len(), 2);
    assert_eq!(compiled("a*").find_ranges("baab", 100), vec![1..3]);
    assert!(compiled("a").find_at("a", 9).is_none());
}

#[test]
fn backwards_search_sees_matches_that_overlap() {
    let found = compiled("aa").rfind_before("aaaa", 3).map(|m| m.start);
    assert_eq!(found, Some(2));
    assert!(compiled("aa").rfind_before("aaaa", 0).is_none());
}

#[test]
fn malformed_patterns_are_errors_not_panics() {
    for bad in ["(", ")", "[a", "*a", "a{3,1}", "\\", "a**", "[z-a]", "^*"] {
        assert!(Regex::new(bad, false).is_err(), "{bad} must not compile");
    }
    assert_eq!(
        Regex::new(&"a".repeat(2000), false).err(),
        Some(Error::TooLong)
    );
    for huge in ["(a{100}){100}", "a{99999999999999999999}", r"\w{4000}"] {
        assert_eq!(Regex::new(huge, false).err(), Some(Error::TooBig), "{huge}");
    }
}

#[test]
fn errors_are_one_readable_line() {
    let said = |pattern: &str| Regex::new(pattern, false).err().map(|e| e.to_string());
    assert_eq!(said("(a").as_deref(), Some("unclosed group"));
    assert_eq!(said("a)").as_deref(), Some("unopened group"));
    assert_eq!(said("[a").as_deref(), Some("unclosed character class"));
    assert_eq!(said("+").as_deref(), Some("nothing to repeat"));
    assert_eq!(
        said("a(?=b)").as_deref(),
        Some("look-around is not supported")
    );
    assert_eq!(
        said(r"(a)\1").as_deref(),
        Some("backreferences are not supported")
    );
}

#[test]
fn patterns_that_backtrack_elsewhere_finish_at_once() {
    let text = format!("{}b", "a".repeat(100_000));
    assert!(compiled("(a|aa)+$").find_at(&text, 0).is_none());
    assert!(compiled("(a*)*c").find_at(&text, 0).is_none());
}

#[test]
fn replacements_fill_groups_and_keep_other_text() {
    let re = compiled(r"(?<key>\w+)=(\w+)");
    let text = "size=big";
    let found = re.find_at(text, 0).unwrap_or_else(|| panic!("no match"));
    let fill = |replacement: &str| re.expand(text, &found, replacement);
    assert_eq!(fill("$2=$1"), "big=size");
    assert_eq!(fill(r"\2 \1"), "big size");
    assert_eq!(fill("${key}:$<key>"), "size:size");
    assert_eq!(fill("${1}0 [$0] $&"), "size0 [size=big] size=big");
    assert_eq!(fill("R&D $$1 $9 $ ${nope}"), "R&D $1 $9 $ ${nope}");
    assert_eq!(fill(r"\U$1\E \u$2\n\t\\"), "SIZE Big\n\t\\");
}
