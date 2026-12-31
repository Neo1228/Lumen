//! The pair page's own script, run against a served fingerprint that does and does not match
//! the one in the pairing link.

use std::process::Stdio;

use super::harness::TempDir;

const SERVED: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// What a browser gives the script; only what the page touches.
const BROWSER: &str = r#"
const calls = [], listeners = {}, elements = {};
const element = () => ({ hidden: false, textContent: '', disabled: false, className: '',
  name: { value: '' }, code: { value: '123456' }, classList: { add() {} }, appendChild() {},
  addEventListener(type, run) { listeners[type] = run; }, querySelectorAll: () => [] });
globalThis.document = { documentElement: {}, title: '', createElement: element,
  querySelectorAll: () => [], getElementById: id => elements[id] || (elements[id] = element()) };
globalThis.location = { hash: '', pathname: '/pair', search: '?fp=' + PINNED,
  hostname: '192.0.2.1', protocol: 'https:', replace() {} };
globalThis.history = { replaceState() {} };
Object.defineProperty(globalThis, 'navigator', { value: { language: 'en', languages: ['en'] } });
globalThis.fetch = async url => { calls.push(url);
  return { ok: url === '/api/tls', json: async () => ({ fingerprint: SERVED }) }; };
"#;

/// Wait for the check, press Pair, report what was asked of the server.
const PRESS_PAIR: &str = r#"
setTimeout(() => { listeners.submit({ preventDefault() {} });
  setTimeout(() => console.log(JSON.stringify({ calls, disabled: !!elements.submit.disabled })), 50);
}, 50);
"#;

fn inline_scripts(page: &str) -> String {
    page.split("<script>")
        .skip(1)
        .filter_map(|rest| rest.split_once("</script>"))
        .map(|(script, _)| script)
        .collect()
}

/// The report of one run, or `None` on a computer without Node (CI runners have it).
fn run(pinned: &str) -> Result<Option<serde_json::Value>, String> {
    let dir = TempDir::new("pair-page")?;
    let page = include_str!("../../../assets/pair.html");
    let strings = include_str!("../../../assets/strings.js");
    let program = format!(
        "const PINNED = '{pinned}', SERVED = '{SERVED}';\n{BROWSER}\n{strings}\n{}\n{PRESS_PAIR}",
        inline_scripts(page)
    );
    let file = dir.join("page.js");
    std::fs::write(&file, program).map_err(|err| err.to_string())?;
    let output = lumen_common::proc::command("node")
        .arg(&file)
        .stdin(Stdio::null())
        .output();
    let output = match output {
        Ok(output) => output,
        Err(err) if lumen_common::proc::login_env::var_os("CI").is_none() => {
            eprintln!("skipped: node is not available ({err})");
            return Ok(None);
        }
        Err(err) => return Err(format!("node: {err}")),
    };
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    serde_json::from_slice(&output.stdout)
        .map(Some)
        .map_err(|err| err.to_string())
}

#[test]
fn a_wrong_fingerprint_blocks_pairing() -> Result<(), String> {
    let Some(matching) = run(SERVED)? else {
        return Ok(());
    };
    assert_eq!(matching["calls"][1], "/api/pair", "{matching}");
    assert_eq!(matching["disabled"], false, "{matching}");

    let Some(wrong) = run(&"0".repeat(64))? else {
        return Ok(());
    };
    assert_eq!(wrong["calls"], serde_json::json!(["/api/tls"]), "{wrong}");
    assert_eq!(wrong["disabled"], true, "{wrong}");
    Ok(())
}
