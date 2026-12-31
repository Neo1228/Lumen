//! The request bytes of every wire, over a tool round and a cut answer. The providers cache by
//! prefix: a changed byte is a lost cache. Tool definitions are named, not pinned.

use lumen_common::testutil::TestDir;
use lumen_core::session::{ToolExchange, ToolRound};
use serde_json::{Value, json};

use super::wires::{AGENTIC, ALL, Step, WireCase, said};
use crate::types::{ImageAttachment, Role};

/// The bodies of one recorded conversation, one per line, each after the names of its tools.
fn recorded(wire: WireCase) -> String {
    let dir = TestDir::with_prefix("lumen-golden", "wire").canonical();
    std::fs::write(dir.join("a.txt"), "alpha\n").expect("write");
    let mut request = wire.request(&dir);
    let mut first = said(Role::User, "one");
    first.images = vec![ImageAttachment {
        name: "p.png".into(),
        media_type: "image/png".into(),
        data: "QUJD".into(),
    }];
    let mut answered = said(Role::Assistant, "seen");
    answered.rounds = vec![ToolRound {
        text: "look".into(),
        calls: vec![ToolExchange {
            id: "p.1:0".into(),
            name: "read_file".into(),
            arguments: r#"{"path":"a.txt"}"#.into(),
            result: "old".into(),
        }],
        ..ToolRound::default()
    }];
    request.messages = vec![
        first,
        answered,
        said(Role::System, "extra"),
        said(Role::User, "go"),
    ];
    let mut steps = vec![Step::Length("Part "), Step::Say("done")];
    if AGENTIC.contains(&wire) {
        steps.insert(
            0,
            Step::Calls(
                "Looking.",
                vec![
                    ("list_dir", json!({"path": "."})),
                    ("read_file", json!({"path": "a.txt"})),
                ],
            ),
        );
    }
    let (_, bodies) = wire.run(&request, &steps, |_| {});
    assert_eq!(bodies.len(), steps.len(), "{wire:?}");
    bodies.iter().map(|body| pinned(body) + "\n").collect()
}

fn pinned(body: &str) -> String {
    let parsed: Value = serde_json::from_str(body).expect("body");
    let Some(tools) = parsed.get("tools") else {
        return body.to_string();
    };
    let list = match tools[0]["functionDeclarations"].as_array() {
        Some(declared) => declared.clone(),
        None => tools.as_array().cloned().unwrap_or_default(),
    };
    let names: Vec<&str> = list
        .iter()
        .filter_map(|tool| {
            tool["name"]
                .as_str()
                .or_else(|| tool["function"]["name"].as_str())
        })
        .collect();
    let body = body.replace(&tools.to_string(), "<tools>");
    format!("{}\n{body}", names.join(" "))
}

#[test]
fn every_wire_sends_the_recorded_bytes() {
    for wire in ALL {
        let name = format!("{wire:?}").to_lowercase();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/tests/golden")
            .join(format!("{name}.txt"));
        let now = recorded(wire);
        let kept = std::fs::read_to_string(&path).expect("recorded bytes");
        assert_eq!(now, kept, "{name}");
    }
}
