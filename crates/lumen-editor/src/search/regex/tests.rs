use super::*;

fn find(pattern: &str, text: &str) -> Option<(usize, usize)> {
    Regex::new(pattern, false)
        .ok()?
        .find_at(text, 0)
        .ok()?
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
    assert_eq!(find("[a-c]+", "xxabcabx"), Some((2, 7)));
    assert_eq!(find("[^a-c]+", "abxyc"), Some((2, 4)));
    assert_eq!(find(r"\d{2,3}", "a1 22 3333"), Some((3, 5)));
    assert_eq!(find(r"\bcat\b", "concat cat"), Some((7, 10)));
    assert_eq!(find("a.c", "a\nc abc"), Some((4, 7)), "dot skips newline");
    assert_eq!(find("colou?r", "my color"), Some((3, 8)));
    assert_eq!(find("(?:ab)+", "xababab"), Some((1, 7)));
    assert_eq!(find("{literal}", "a {literal} b"), Some((2, 11)));
}

#[test]
fn alternation_groups_and_lazy_quantifiers() {
    let re = Regex::new("(a|b)(c+?)", false).unwrap_or_else(|e| panic!("{e}"));
    let m = re.find_at("xbccc", 0).ok().flatten();
    let m = m.unwrap_or_else(|| panic!("no match"));
    assert_eq!((m.start, m.end), (1, 3), "lazy takes one c");
    assert_eq!(m.groups, vec![Some((1, 2)), Some((2, 3))]);
    assert_eq!(find("foo|bar|baz", "xx baz"), Some((3, 6)));
}

#[test]
fn case_insensitive_and_unicode() {
    let re = Regex::new("straße|ÉCOLE", true).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(re.find_at("an école", 0), Ok(Some(_))));
    let emoji = Regex::new("b", false).unwrap_or_else(|e| panic!("{e}"));
    let m = emoji.find_at("😀b", 0).ok().flatten();
    assert_eq!(
        m.map(|m| (m.start, m.end)),
        Some((4, 5)),
        "byte offsets on char boundaries"
    );
}

#[test]
fn find_all_handles_empty_matches_and_limits() {
    let re = Regex::new("a*", false).unwrap_or_else(|e| panic!("{e}"));
    let all = re.find_all("baab", 100).unwrap_or_default();
    let spans: Vec<_> = all.iter().map(|m| (m.start, m.end)).collect();
    assert_eq!(spans, vec![(0, 0), (1, 3), (3, 3), (4, 4)]);
    let word = Regex::new(r"\w+", false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(word.find_all("a b c d", 2).map(|v| v.len()), Ok(2));
}

#[test]
fn rfind_before_gives_the_last_earlier_match() {
    let re = Regex::new("ab", false).unwrap_or_else(|e| panic!("{e}"));
    let m = re.rfind_before("ab ab ab", 6).ok().flatten();
    assert_eq!(m.map(|m| m.start), Some(3));
    assert_eq!(re.rfind_before("ab ab", 0).ok().flatten(), None);
}

#[test]
fn expand_fills_groups_and_escapes() {
    let re = Regex::new(r"(\w+)@(\w+)", false).unwrap_or_else(|e| panic!("{e}"));
    let text = "mail bob@host now";
    let m = re
        .find_at(text, 0)
        .ok()
        .flatten()
        .unwrap_or_else(|| panic!("no match"));
    assert_eq!(re.expand(text, &m, "$2:$1"), "host:bob");
    assert_eq!(re.expand(text, &m, r"\2/\1 [&]"), "host/bob [bob@host]");
    assert_eq!(re.expand(text, &m, r"a\nb\\c\&"), "a\nb\\c&");
    assert_eq!(re.expand(text, &m, "$$9"), "$9", "$$ is a literal dollar");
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
    assert_eq!(
        Regex::new("(a{100}){100}", false).err(),
        Some(Error::TooBig)
    );
}

#[test]
fn catastrophic_patterns_give_up_instead_of_hanging() {
    let re = Regex::new("(a|aa)+$", false).unwrap_or_else(|e| panic!("{e}"));
    let text = format!("{}b", "a".repeat(64));
    assert_eq!(re.find_at(&text, 0), Err(Error::TooComplex));
    // An empty loop body terminates.
    let empty = Regex::new("(a*)*b", false).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(empty.find_at("aaab", 0), Ok(Some(_))));
}
