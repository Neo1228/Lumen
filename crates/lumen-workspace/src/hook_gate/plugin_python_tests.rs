//! A plugin written in Python that imports a module of its own, on every system and without a
//! sandbox: Python would write a cache beside the module, into the checked copy.

use std::fs;
use std::sync::Arc;

use lumen_common::testutil::TestDir;
use serde_json::json;

use super::{Verdict, take_unanswered_in};
use crate::plugins::{discover, v2::consent};
use crate::tool_pipeline::{GateSet, Pipeline, ToolCall};

const JUDGE: &str = r#"
import json, os, stat, sys

for line in sys.stdin:
    message = json.loads(line)
    if message.get("method") == "exit":
        break
    if "id" not in message:
        continue
    result = {}
    if message["method"] == "hook":
        import rules
        folder = os.environ["LUMEN_PLUGIN_DIR"]
        mode = oct(stat.S_IMODE(os.stat(folder).st_mode))
        cache = os.environ.get("PYTHONDONTWRITEBYTECODE")
        result = {"decision": "refuse", "reason": f"{rules.WHY} cache={cache} mode={mode}"}
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
"#;

fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|name| {
        let mut command = lumen_common::proc::command(name);
        command
            .args(["-c", "import json"])
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .is_ok_and(|output| output.status.success())
    })
}

#[test]
fn a_python_plugin_with_a_module_of_its_own_judges_every_call() {
    let Some(python) = python() else {
        assert!(
            lumen_common::proc::login_env::var_os("CI").is_none(),
            "the runners have Python"
        );
        return;
    };
    let root = TestDir::new("python-gate").canonical();
    let (work, data) = (root.join("work"), root.join("data"));
    let dir = data.join("plugins/judge");
    assert!(fs::create_dir_all(&work).is_ok() && fs::create_dir_all(&dir).is_ok());
    // Test builds tell Python to write no cache. Empty, as here, the variable says nothing, which
    // is how a product build starts out.
    let env = json!({"PYTHONDONTWRITEBYTECODE": ""});
    let manifest = json!({
        "manifestVersion": 2, "id": "judge", "name": "Judge", "version": "1.0.0",
        "execution": "command", "engines": {"lumen": ">=0.1.0"},
        "main": {"program": python, "args": ["judge.py"], "env": env},
        "contributes": {"hooks": [{"event": "on_pre_tool_use"}]}
    });
    for (name, text) in [
        ("lumen-plugin.json", manifest.to_string()),
        ("judge.py", JUDGE.to_owned()),
        ("rules.py", "WHY = 'strict'\n".to_owned()),
    ] {
        assert!(fs::write(dir.join(name), text).is_ok());
    }
    for plugin in discover(&work, &data) {
        assert_eq!(consent::grant_plugin(&data, &plugin), Ok(()));
    }
    let gates = GateSet::load(&data, &work, &[]);
    let pipeline = Pipeline::new(Arc::new(gates), "lumen", Arc::default());
    for _ in 0..3 {
        let verdict = pipeline.admit(&ToolCall {
            agent: "lumen",
            subagent: false,
            name: "run_command",
            args: &json!({"command": "ls"}),
            paths: &[],
            root: &work,
        });
        assert!(
            matches!(&verdict, Verdict::Deny(why) if why.contains("strict cache=1 mode=")),
            "{verdict:?}"
        );
        if cfg!(unix) {
            let closed = matches!(&verdict, Verdict::Deny(why) if why.ends_with("mode=0o500"));
            assert!(closed, "{verdict:?}");
        }
    }
    assert_eq!(take_unanswered_in(&data), []);
}
