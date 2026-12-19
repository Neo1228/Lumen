//! Golden launch plans: the exact program, argv, environment and post-start paste of every
//! catalog agent in six scenarios. A diff here means a launch changed; review it, then
//! regenerate with `UPDATE_GOLDEN=1 cargo test -p lumen-agents --test golden`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write;
use std::path::PathBuf;

use lumen_agents::launch::{Delivery, LaunchRequest, Permission, ResumeTarget, plan};
use lumen_agents::{AGENTS, Platform};

const BRIEF: &str = "Fix `src/lib.rs`\n- [ ] run $(id); echo \"done\"";

fn render() -> String {
    let user_args = vec!["--verbose".to_owned()];
    let user_env = vec![("FOO".to_owned(), "bar baz".to_owned())];
    let mut out = String::new();
    for agent in &AGENTS {
        for scenario in ["fresh", "prompt", "yolo-model", "auto", "draft", "resume"] {
            let mut req = LaunchRequest::new(agent, Platform::Linux);
            req.lead_line = Some("Complete the task below.");
            match scenario {
                "prompt" => req.prompt = Some(BRIEF),
                "yolo-model" => {
                    req.permission = Permission::Yolo;
                    req.model = Some("m1");
                    req.user_args = &user_args;
                    req.user_env = &user_env;
                    req.prompt = Some("hi");
                }
                "auto" => req.permission = Permission::Auto,
                "draft" => {
                    req.prompt = Some("hello");
                    req.delivery = Delivery::Draft;
                }
                "resume" => {
                    req.resume = Some(ResumeTarget {
                        id: "sess-1",
                        transcript_path: Some("/t/s.jsonl"),
                    });
                }
                _ => {}
            }
            let _ = write!(
                out,
                "## {} / {scenario} ({})\n{}\n",
                agent.id,
                agent.injection.id(),
                plan(&req).describe()
            );
        }
    }
    out
}

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join("launch_plans.txt")
}

#[test]
fn launch_plans_match_the_golden_file() {
    let actual = render();
    let path = golden_path();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    if expected != actual {
        let first = expected
            .lines()
            .zip(actual.lines())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| expected.lines().count().min(actual.lines().count()));
        panic!(
            "golden launch plans differ near line {}:\n  golden: {:?}\n  actual: {:?}\nregenerate with UPDATE_GOLDEN=1",
            first + 1,
            expected.lines().nth(first),
            actual.lines().nth(first)
        );
    }
}

#[test]
fn the_golden_file_covers_every_agent_and_scenario() {
    let text = render();
    assert_eq!(text.matches("\n## ").count() + 1, 47 * 6);
    // Spot-check the reference behaviours the file pins down.
    assert!(text.contains("## codex / prompt (argv)\nprogram: codex\nargs:\n  - \"--\""));
    assert!(text.contains(
        "## kiro / fresh (stdin-after-start)\nprogram: kiro-cli\nargs:\n  - \"chat\"\n  - \"--tui\""
    ));
    assert!(text.contains("## hermes / prompt (hermes-query)"));
}
