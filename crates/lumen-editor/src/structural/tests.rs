use super::*;

fn matched<'a>(grammar: Grammar, pattern: &str, source: &'a str) -> Vec<&'a str> {
    Rule::new(grammar, pattern, None)
        .expect("pattern")
        .find(source, 100)
        .into_iter()
        .map(|hit| &source[hit.range])
        .collect()
}

#[test]
fn a_pattern_matches_syntax_and_not_text_in_every_grammar() {
    let cases = [
        (
            Grammar::Rust,
            "$A.unwrap()",
            "fn f() { let a = x\n    .unwrap(); let s = \"y.unwrap()\"; }",
            "x\n    .unwrap()",
        ),
        (
            Grammar::TypeScript,
            "console.log($$$ARGS)",
            "const s = 'console.log(1)'; console.log(a, b);",
            "console.log(a, b)",
        ),
        (
            Grammar::Tsx,
            "useState($A)",
            "function C() { const [a] = useState( 0 ); return <p>{a}</p>; }",
            "useState( 0 )",
        ),
        (
            Grammar::Python,
            "print($A)",
            "# print(0)\nprint(value)\n",
            "print(value)",
        ),
        (
            Grammar::Go,
            "errors.New($MSG)",
            "package p\nvar e = errors.New(\"no\")\n",
            "errors.New(\"no\")",
        ),
    ];
    for (grammar, pattern, source, found) in cases {
        assert_eq!(matched(grammar, pattern, source), [found], "{grammar:?}");
    }
}

#[test]
fn a_rewrite_moves_the_captures_and_leaves_the_rest_alone() {
    let rule = Rule::new(
        Grammar::Rust,
        "$A.map($F).unwrap_or(false)",
        Some("$A.is_some_and($F)"),
    )
    .expect("rule");
    let source = "fn t() {\n    a.map(f).unwrap_or(false); // keep\n    b()\n        .map(|x| x > 1)\n        .unwrap_or(false);\n}\n";
    let (out, count) = rule.apply(source).expect("applies");
    assert_eq!(count, 2);
    assert_eq!(
        out,
        "fn t() {\n    a.is_some_and(f); // keep\n    b().is_some_and(|x| x > 1);\n}\n"
    );
}

#[test]
fn nested_matches_are_taken_once_from_the_outside() {
    let rule = Rule::new(Grammar::TypeScript, "f($A)", Some("g($A)")).expect("rule");
    let (out, count) = rule.apply("f(f(x));").expect("applies");
    assert_eq!((out.as_str(), count), ("g(f(x));", 1));
}

#[test]
fn a_rule_that_cannot_be_right_is_refused() {
    for unusable in ["  ", "fn ("] {
        assert_eq!(
            Rule::new(Grammar::Rust, unusable, None).map(|_| ()),
            Err(RuleError::Pattern)
        );
    }
    assert_eq!(
        Rule::new(Grammar::Rust, "$A.unwrap()", Some("$B?")).map(|_| ()),
        Err(RuleError::UnknownVariable("B".to_owned()))
    );
    let broken = Rule::new(Grammar::Rust, "$A.unwrap()", Some("$A.(")).expect("rule");
    assert_eq!(
        broken.apply("fn f() { x.unwrap(); }"),
        Err(RuleError::BreaksSyntax)
    );
}

fn lines(grammar: Grammar, source: &str) -> Vec<String> {
    outline(grammar, source)
        .into_iter()
        .map(|symbol| {
            format!(
                "{}{} {} {}",
                "  ".repeat(usize::from(symbol.depth)),
                symbol.kind,
                symbol.name,
                symbol.line
            )
        })
        .collect()
}

#[test]
fn outlines_list_items_and_members() {
    assert_eq!(
        lines(
            Grammar::Rust,
            "pub struct A;\nimpl Display for A {\n    fn fmt(&self) {}\n}\nmod tests {\n    fn t() {}\n}\n"
        ),
        [
            "struct A 1",
            "impl Display for A 2",
            "  fn fmt 3",
            "mod tests 5"
        ]
    );
    assert_eq!(
        lines(
            Grammar::Tsx,
            "export class A {\n  run() {}\n}\nexport const go = () => 1;\ninterface B {}\n"
        ),
        [
            "class A 1",
            "  method run 2",
            "function go 4",
            "interface B 5"
        ]
    );
    assert_eq!(
        lines(
            Grammar::Python,
            "class A:\n    @x\n    def run(self):\n        pass\n"
        ),
        ["class A 1", "  def run 3"]
    );
    assert_eq!(
        lines(
            Grammar::Go,
            "package p\ntype A struct{}\nfunc (a *A) Run() {}\nfunc New() {}\n"
        ),
        ["type A 2", "func (a *A) Run 3", "func New 4"]
    );
}

#[test]
fn files_are_matched_to_grammars_by_extension() {
    assert_eq!(Grammar::for_path("a/b.jsx"), Some(Grammar::Tsx));
    assert_eq!(Grammar::for_path("a/b.PY"), Some(Grammar::Python));
    assert_eq!(Grammar::for_path("a/b.txt"), None);
    assert_eq!(Grammar::for_path("Makefile"), None);
}
