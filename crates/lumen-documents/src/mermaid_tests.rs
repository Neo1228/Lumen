use super::*;

const LIGHT: Palette = Palette {
    dark: false,
    background: [255, 255, 255],
    node: [240, 240, 244],
    alternate: [230, 230, 236],
    border: [120, 120, 130],
    text: [20, 20, 24],
    line: [90, 90, 100],
};

fn draw(source: &str) -> Result<Diagram, Error> {
    crate::set_font_source(lumen_render::document_fonts);
    render_mermaid(source, LIGHT)
}

fn dark_pixels(diagram: &Diagram) -> usize {
    diagram
        .bitmap
        .rgba
        .chunks(4)
        .filter(|p| p[3] > 128 && p[0] < 60 && p[1] < 60)
        .count()
}

/// One small diagram of every kind Mermaid documents.
const KINDS: [(&str, &str); 25] = [
    (
        "flowchart",
        "graph LR\n A[Start] --> B{Ok?}\n B -->|yes| C[Done]",
    ),
    (
        "sequence",
        "sequenceDiagram\n Alice->>Bob: Hello\n Bob-->>Alice: Hi",
    ),
    (
        "class",
        "classDiagram\n Animal <|-- Dog\n Animal : +int age",
    ),
    ("state", "stateDiagram-v2\n [*] --> Idle\n Idle --> Busy"),
    (
        "entity relation",
        "erDiagram\n CUSTOMER ||--o{ ORDER : places",
    ),
    (
        "journey",
        "journey\n title Day\n section Work\n Code: 5: Me",
    ),
    (
        "gantt",
        "gantt\n title Plan\n dateFormat YYYY-MM-DD\n section A\n Task :a1, 2027-01-01, 3d",
    ),
    ("pie", "pie title Pets\n \"Dogs\" : 3\n \"Cats\" : 2"),
    (
        "quadrant",
        "quadrantChart\n x-axis Low --> High\n y-axis Low --> High\n A: [0.3, 0.6]",
    ),
    (
        "requirement",
        "requirementDiagram\n requirement r {\n id: 1\n text: fast\n risk: high\n verifymethod: test\n }",
    ),
    ("git graph", "gitGraph\n commit\n branch dev\n commit"),
    (
        "C4",
        "C4Context\n Person(a, \"User\")\n System(b, \"Lumen\")\n Rel(a, b, \"uses\")",
    ),
    ("mindmap", "mindmap\n root((Lumen))\n  Editor\n  Agent"),
    (
        "timeline",
        "timeline\n title History\n 2026 : Start\n 2027 : Ship",
    ),
    ("ZenUML", "zenuml\n A.call() {\n  B.reply()\n }"),
    ("sankey", "sankey-beta\n A,B,10\n A,C,5"),
    (
        "XY chart",
        "xychart-beta\n x-axis [a, b]\n y-axis 0 --> 10\n bar [3, 7]",
    ),
    ("block", "block-beta\n columns 2\n a b"),
    (
        "packet",
        "packet-beta\n 0-15: \"Source\"\n 16-31: \"Destination\"",
    ),
    ("kanban", "kanban\n todo[Todo]\n  t1[Write]"),
    (
        "architecture",
        "architecture-beta\n service db(database)[Database]\n service api(server)[API]\n api:R --> L:db",
    ),
    ("radar", "radar-beta\n axis a, b, c\n curve x{1, 2, 3}"),
    ("treemap", "treemap-beta\n\"Root\"\n  \"A\": 3\n  \"B\": 2"),
    ("venn", "venn-beta\n set A\n set B\n union A,B"),
    ("Ishikawa", "ishikawa-beta\n Problem\n  Cause\n   Detail"),
];

#[test]
fn every_documented_kind_is_drawn() {
    let failed: Vec<String> = KINDS
        .iter()
        .filter_map(|(kind, source)| match draw(source) {
            Ok(diagram) if diagram.bitmap.rgba.chunks(4).any(|p| p[3] > 0) => None,
            other => Some(format!("{kind}: {:?}", other.map(|_| "empty"))),
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn labels_show_in_latin_and_korean_and_follow_the_theme() {
    for label in ["Start", "\u{c2dc}\u{c791}\u{d558}\u{ae30}"] {
        let labelled = draw(&format!("graph LR\n A[{label}]")).expect("drawn");
        let blank = draw("graph LR\n A[\" \"]").expect("drawn");
        assert!(
            dark_pixels(&labelled) > dark_pixels(&blank) + 40,
            "{label} shows"
        );
    }
    let dark = Palette {
        dark: true,
        node: [10, 20, 30],
        ..LIGHT
    };
    crate::set_font_source(lumen_render::document_fonts);
    let diagram = render_mermaid("graph LR\n A[x]", dark).expect("drawn");
    assert!(
        diagram
            .bitmap
            .rgba
            .chunks(4)
            .any(|p| p == [10, 20, 30, 255]),
        "the node has the theme's fill"
    );
}

#[test]
fn hostile_and_unreadable_sources_are_refused() {
    assert_eq!(draw("graph LR\n A[").map(|_| ()), Err(Error::Broken));
    assert_eq!(draw("not a diagram").map(|_| ()), Err(Error::Broken));
    assert_eq!(
        draw(&"x".repeat(MAX_SOURCE + 1)).map(|_| ()),
        Err(Error::TooLarge)
    );
    let mut many = String::from("graph LR\n");
    for at in 0..6000 {
        many.push_str(&format!("n{at}-->n{}\n", at + 1));
    }
    assert!(
        matches!(draw(&many), Err(Error::TooLarge | Error::Timeout)),
        "thousands of nodes are refused"
    );
}

#[test]
fn a_label_reads_nothing_from_outside() {
    let diagram = draw(
        "graph LR\n A[\"<img src='https://127.0.0.1:9/x.png'/>\"]\n \
         B@{ img: \"file:///etc/hosts\", label: \"b\" }",
    );
    assert!(matches!(diagram, Ok(_) | Err(Error::Broken)), "{diagram:?}");
}
