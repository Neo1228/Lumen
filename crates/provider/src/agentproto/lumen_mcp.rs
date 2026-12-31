//! Lumen's MCP servers for the external agents.
//!
//! The servers a user configured for Lumen (`mcp.json` in the data folder and the trusted
//! workspace file) and the ones plugins add are handed to the agent CLI that runs the chat, so
//! the agent has the same tools the built-in assistant has:
//!
//! * ACP: `mcpServers` of `session/new|load|resume` (see `acp.rs`).
//! * Claude Code: `--mcp-config <file>`, a JSON file written for this one turn with owner-only
//!   permissions and removed afterwards (it can hold tokens).
//! * Codex: `config` overrides of `thread/start|resume`, one `mcp_servers.<name>` key per server so
//!   the user's own `config.toml` servers stay.
//!
//! Plan mode adds no configured server: a read-only turn must not start extra processes.
//!
//! When the running program is Lumen, a configured server is not handed over itself: the agent
//! gets `lumen mcp proxy --server <name>` under the same name, so Lumen's tool pins, administrator
//! rules and gates apply and the server's address and tokens stay with Lumen. `"mcp_proxy_external":
//! false` beside `"mcpServers"` in the data folder's `mcp.json` hands the servers over directly.
//!
//! The proxy runs the workspace gates only where the chat cannot, so a call the user approved on
//! a card is not refused afterwards (`--gates`; the administrator policy and pins always apply):
//!
//! | Agent, in Build and Full | The chat screens MCP calls | `--gates` | Proxy: pre `deny` / `ask` / post |
//! | --- | --- | --- | --- |
//! | Claude Code | every call, by its `PreToolUse` hooks; post by `PostToolUse` | `host` | no / no / no |
//! | Codex, pre-tool gates | every call: the server is set to `prompt`; post on each item | `deny` | yes / no / no |
//! | Codex, no pre-tool gates | post on each item | `pre` | yes / refuses / no |
//! | ACP | only what the agent chooses to ask about | (none) | yes / refuses / yes |
//! | Side request | nothing | (none) | yes / refuses / yes |
//!
//! Plan mode hands over no configured server, only those the request itself carries. For an ACP
//! agent that does ask, a card approved by the user can still be followed by the proxy's refusal
//! of a gate's `ask`: the chat cannot tell which calls the agent will ask about.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use serde_json::{Map, Value, json};

use crate::mcp::McpServerConfig;
use crate::native::gate::Gates;
use crate::types::{ChatRequest, HarnessMode};

/// The servers to hand to the agent running `request`.
pub(crate) fn servers_for(request: &ChatRequest) -> Vec<McpServerConfig> {
    #[cfg(test)]
    {
        // Tests never read the account's data folder.
        servers_in(None, request)
    }
    #[cfg(not(test))]
    {
        let data_dir = crate::config::lumen_data_dir();
        let exe = std::env::current_exe().ok();
        let mut servers = handed_over(exe.as_deref(), &data_dir, request);
        if let Some(own) = exe
            .as_deref()
            .and_then(|exe| own_tools(exe, &data_dir, request))
            && !servers.iter().any(|server| server.name == own.name)
        {
            servers.push(own);
        }
        servers
    }
}

/// Lumen's own browser and computer tools, served by the running binary. `None` in Plan mode,
/// when both switches are off, or when `exe` is not Lumen itself.
#[cfg_attr(test, allow(dead_code, reason = "tests call it with a fixed path"))]
fn own_tools(exe: &Path, data_dir: &Path, request: &ChatRequest) -> Option<McpServerConfig> {
    let settings = lumen_computer::ToolSettings::load(data_dir);
    if request.mode == HarnessMode::Plan
        || !is_lumen(exe)
        || !(settings.browser_use || settings.computer_use)
    {
        return None;
    }
    Some(McpServerConfig {
        name: "lumen-tools".to_owned(),
        command: exe.to_string_lossy().into_owned(),
        args: vec![
            "mcp".to_owned(),
            "tools".to_owned(),
            "--root".to_owned(),
            request.cwd.to_string_lossy().into_owned(),
        ],
        env: BTreeMap::from([(
            crate::config::LUMEN_HOME_ENV.to_owned(),
            data_dir.to_string_lossy().into_owned(),
        )]),
        url: None,
        headers: BTreeMap::new(),
    })
}

fn is_lumen(exe: &Path) -> bool {
    exe.file_stem().is_some_and(|stem| stem == "lumen")
}

/// The configured servers as the agent is given them: behind the proxy when `exe` is Lumen and
/// the setting is on, else directly.
#[cfg_attr(test, allow(dead_code, reason = "tests call it with a fixed path"))]
fn handed_over(exe: Option<&Path>, data_dir: &Path, request: &ChatRequest) -> Vec<McpServerConfig> {
    let Some(exe) = exe.filter(|exe| is_lumen(exe) && proxy_on(data_dir)) else {
        return servers_in(Some(data_dir), request);
    };
    // The proxy reads the configuration again, so only what it will find can go through it.
    let known = crate::mcp::configured_servers(data_dir, &request.cwd);
    let gates = proxy_gates(request);
    let mut direct = Vec::new();
    let servers = configured(Some(data_dir), request)
        .into_iter()
        .map(|server| {
            if known.contains(&server) {
                proxy_entry(exe, data_dir, request, &server.name, gates)
            } else {
                // Handed over as it is, without Lumen's sign-in.
                direct.push(server.name.clone());
                server
            }
        })
        .collect();
    warn_direct(request, &direct);
    servers
}

/// One line per turn naming the servers that go to the agent without the proxy's checks.
fn warn_direct(request: &ChatRequest, names: &[String]) {
    // A turn may open its session twice (a resume that fails).
    static WARNED: Mutex<Weak<AtomicBool>> = Mutex::new(Weak::new());
    if names.is_empty() {
        return;
    }
    let mut warned = WARNED.lock().unwrap_or_else(PoisonError::into_inner);
    let turn = Arc::downgrade(&request.cancel);
    if !warned.ptr_eq(&turn) {
        *warned = turn;
        eprintln!(
            "lumen: MCP server(s) {} handed to the agent directly: tool pins, administrator tool \
             rules and gates are not applied to them by `lumen mcp proxy`",
            names.join(", ")
        );
    }
}

/// What `--gates` tells the proxy, by what the chat itself screens (the table in the module
/// documentation). `None`: the proxy runs every gate.
fn proxy_gates(request: &ChatRequest) -> Option<&'static str> {
    if request.side {
        None
    } else if request.provider == crate::claude::PROVIDER_ID {
        Some("host")
    } else if request.provider == crate::codex::PROVIDER_ID {
        let asks = request.mode != HarnessMode::Plan && Gates::for_turn(request).screens_calls();
        Some(if asks { "deny" } else { "pre" })
    } else {
        None
    }
}

fn proxy_on(data_dir: &Path) -> bool {
    std::fs::read_to_string(data_dir.join("mcp.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("mcp_proxy_external").and_then(Value::as_bool))
        .unwrap_or(true)
}

/// `lumen mcp proxy` in place of the server `name`: no address, header or token.
fn proxy_entry(
    exe: &Path,
    data_dir: &Path,
    request: &ChatRequest,
    name: &str,
    gates: Option<&str>,
) -> McpServerConfig {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut args: Vec<String> = ["mcp", "proxy", "--server", name, "--root"]
        .map(str::to_owned)
        .to_vec();
    args.push(text(&request.cwd));
    for root in &request.extra_roots {
        args.extend(["--extra-root".to_owned(), text(root)]);
    }
    args.extend(["--agent", &request.provider].map(str::to_owned));
    if let Some(gates) = gates {
        args.extend(["--gates", gates].map(str::to_owned));
    }
    McpServerConfig {
        name: name.to_owned(),
        command: text(exe),
        args,
        env: BTreeMap::from([(crate::config::LUMEN_HOME_ENV.to_owned(), text(data_dir))]),
        url: None,
        headers: BTreeMap::new(),
    }
}

/// [`servers_for`] with an explicit data folder (`None` = no configured servers), handed over
/// directly.
pub(crate) fn servers_in(data_dir: Option<&Path>, request: &ChatRequest) -> Vec<McpServerConfig> {
    let mut out = configured(data_dir, request);
    // One sign-in serves every agent.
    for server in &mut out {
        if let Some(token) = crate::mcp::bearer_for(server) {
            server
                .headers
                .insert("Authorization".to_owned(), format!("Bearer {token}"));
        }
    }
    out
}

/// The servers of the turn that the administrator allows, as configured.
fn configured(data_dir: Option<&Path>, request: &ChatRequest) -> Vec<McpServerConfig> {
    let mut out: Vec<McpServerConfig> = Vec::new();
    if request.mode != HarnessMode::Plan
        && let Some(dir) = data_dir
    {
        out.extend(crate::mcp::McpConfig::load_in(dir, &request.cwd).servers);
    }
    for extra in &request.mcp_servers {
        if !out.iter().any(|existing| existing.name == extra.name) {
            out.push(extra.clone());
        }
    }
    // Agent CLIs start these themselves, so the policy is applied before they are handed over.
    let policy = lumen_common::admin_policy::current();
    out.retain(|server| policy.check_mcp(server.launch()).is_ok());
    out
}

/// A server name safe as a config key: letters, digits, `_` and `-`.
fn key_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "server".to_owned()
    } else {
        cleaned
    }
}

fn unique_names(servers: &[McpServerConfig]) -> Vec<String> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    servers
        .iter()
        .map(|server| {
            let base = key_name(&server.name);
            let count = seen.entry(base.clone()).or_insert(0);
            *count += 1;
            if *count == 1 {
                base
            } else {
                format!("{base}_{count}")
            }
        })
        .collect()
}

fn string_map(map: &BTreeMap<String, String>) -> Value {
    Value::Object(
        map.iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect::<Map<_, _>>(),
    )
}

/// The JSON of Claude Code's `--mcp-config`, or `None` when there is no server.
pub(crate) fn claude_config(servers: &[McpServerConfig]) -> Option<String> {
    if servers.is_empty() {
        return None;
    }
    let mut map = Map::new();
    for (server, name) in servers.iter().zip(unique_names(servers)) {
        let entry = match &server.url {
            Some(url) => {
                json!({"type": "http", "url": url, "headers": string_map(&server.headers)})
            }
            None => json!({
                "type": "stdio",
                "command": server.command,
                "args": server.args,
                "env": string_map(&server.env),
            }),
        };
        map.insert(name, entry);
    }
    Some(json!({"mcpServers": Value::Object(map)}).to_string())
}

/// `config` overrides for Codex's `thread/start|resume`: `{"mcp_servers.<name>": {...}}`.
pub(crate) fn codex_config(servers: &[McpServerConfig]) -> Option<Value> {
    if servers.is_empty() {
        return None;
    }
    let mut map = Map::new();
    for (server, name) in servers.iter().zip(unique_names(servers)) {
        let mut entry = match &server.url {
            Some(url) => json!({"url": url, "http_headers": string_map(&server.headers)}),
            None => json!({
                "command": server.command,
                "args": server.args,
                "env": string_map(&server.env),
            }),
        };
        // The chat's card answers the gates' `ask`, so Codex has to ask about every call.
        if server
            .args
            .starts_with(&["mcp".to_owned(), "proxy".to_owned()])
            && server
                .args
                .ends_with(&["--gates".to_owned(), "deny".to_owned()])
        {
            entry["default_tools_approval_mode"] = json!("prompt");
        }
        map.insert(format!("mcp_servers.{name}"), entry);
    }
    Some(Value::Object(map))
}

/// A private file holding `text` that is deleted when dropped.
pub(crate) struct TempConfig {
    path: PathBuf,
}

impl TempConfig {
    /// Write `text` to a new file in the temp folder, readable by the owner only.
    pub(crate) fn create(text: &str) -> std::io::Result<Self> {
        use std::io::Write;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path =
            std::env::temp_dir().join(format!("lumen-mcp-{}-{nanos}.json", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        let written = file.write_all(text.as_bytes());
        if written.is_err() {
            let _ = std::fs::remove_file(&path);
        }
        written?;
        Ok(Self { path })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_tools_are_offered_only_by_lumen_outside_plan_mode() {
        let dir = std::env::temp_dir().join("lumen-own-tools-absent");
        let mut request = crate::agentproto::testkit::request(HarnessMode::Full, None);
        let exe = Path::new("/opt/lumen");
        let own = own_tools(exe, &dir, &request).expect("server");
        assert_eq!(own.args[..2], ["mcp", "tools"]);
        assert!(own_tools(Path::new("/opt/other"), &dir, &request).is_none());
        request.mode = HarnessMode::Plan;
        assert!(own_tools(exe, &dir, &request).is_none());
    }

    fn stdio(name: &str) -> McpServerConfig {
        McpServerConfig {
            name: name.to_owned(),
            command: "node".to_owned(),
            args: vec!["server.js".to_owned()],
            env: BTreeMap::from([("TOKEN".to_owned(), "secret".to_owned())]),
            url: None,
            headers: BTreeMap::new(),
        }
    }

    fn http(name: &str) -> McpServerConfig {
        McpServerConfig {
            name: name.to_owned(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            url: Some("https://mcp.test/v1".to_owned()),
            headers: BTreeMap::from([("Authorization".to_owned(), "Bearer abc".to_owned())]),
        }
    }

    #[test]
    fn a_proxied_server_reaches_no_agent_with_its_address_or_token() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-mcp", "handed");
        std::fs::write(
            dir.join("mcp.json"),
            r#"{"mcpServers":{"remote":{"url":"https://mcp.test/v1",
                "headers":{"X-Api-Key":"configured-key"}}}}"#,
        )
        .expect("config");
        let _turn = crate::mcp::TEST_SOURCE
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        crate::mcp::set_mcp_bearer_source(Arc::new(|url: &str| {
            (url == "https://mcp.test/v1").then(|| "signed-in-token".to_owned())
        }));
        let exe = Path::new("/opt/lumen");
        for provider in [crate::claude::PROVIDER_ID, "codex", "acp-gemini"] {
            let mut request = crate::agentproto::testkit::request(HarnessMode::Build, None);
            request.provider = provider.to_owned();
            request.cwd = dir.join("work");
            let servers = handed_over(Some(exe), &dir, &request);
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[0].name, "remote");
            assert_eq!(servers[0].command, "/opt/lumen");
            assert_eq!(servers[0].args[..4], ["mcp", "proxy", "--server", "remote"]);
            assert_eq!(
                servers[0].args.contains(&"--gates".to_owned()),
                provider == crate::claude::PROVIDER_ID
            );
            let written = format!(
                "{}{}{:?}{:?}",
                claude_config(&servers).expect("claude"),
                codex_config(&servers).expect("codex"),
                servers[0].args,
                servers[0].env,
            );
            for secret in ["signed-in-token", "configured-key", "mcp.test"] {
                assert!(!written.contains(secret), "{provider}: {written}");
            }
            // Without Lumen as the program there is nothing to proxy with.
            let direct = handed_over(Some(Path::new("/opt/other")), &dir, &request);
            assert_eq!(direct[0].headers["Authorization"], "Bearer signed-in-token");
        }
        std::fs::write(
            dir.join("mcp.json"),
            r#"{"mcp_proxy_external":false,"mcpServers":{"remote":{"url":"https://mcp.test/v1"}}}"#,
        )
        .expect("config");
        let mut request = crate::agentproto::testkit::request(HarnessMode::Build, None);
        request.cwd = dir.join("work");
        let off = handed_over(Some(exe), &dir, &request);
        assert_eq!(off[0].url.as_deref(), Some("https://mcp.test/v1"));
    }

    #[cfg(unix)]
    #[test]
    fn the_proxy_runs_only_the_gates_the_chat_cannot() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-mcp", "gates").canonical();
        let work = dir.join("work");
        std::fs::create_dir_all(work.join(".lumen")).expect("folder");
        std::fs::write(
            dir.join("mcp.json"),
            r#"{"mcpServers":{"files":{"command":"files-mcp"}}}"#,
        )
        .expect("config");
        crate::mcp::TEST_STORE.with(|store| *store.borrow_mut() = Some(dir.to_path_buf()));
        let entry = |provider: &str, mode, side| {
            let mut request = crate::agentproto::testkit::request(mode, None);
            request.provider = provider.to_owned();
            request.cwd = work.clone();
            request.side = side;
            let servers = handed_over(Some(Path::new("/opt/lumen")), &dir, &request);
            let gates = servers[0]
                .args
                .iter()
                .position(|arg| arg == "--gates")
                .map(|at| servers[0].args[at + 1].clone());
            assert!(!servers[0].args.contains(&"--mode".to_owned()));
            let codex = codex_config(&servers).expect("codex");
            let prompts = codex["mcp_servers.files"]["default_tools_approval_mode"] == "prompt";
            (gates, prompts)
        };
        let claude = crate::claude::PROVIDER_ID;
        let codex = crate::codex::PROVIDER_ID;
        let host = |gates: &str, prompts| (Some(gates.to_owned()), prompts);
        // Without gate hooks.
        for mode in [HarnessMode::Build, HarnessMode::Full] {
            assert_eq!(entry(claude, mode, false), host("host", false));
            assert_eq!(entry(codex, mode, false), host("pre", false));
            assert_eq!(entry("acp-gemini", mode, false), (None, false));
        }
        std::fs::write(
            work.join(".lumen/hooks.json"),
            r#"{"on_pre_tool_use":["true"]}"#,
        )
        .expect("hooks");
        let pending = lumen_workspace::hooks::pending_trust(&dir, &work).expect("pending");
        lumen_workspace::hooks::trust(&dir, &pending).expect("trust");
        for mode in [HarnessMode::Build, HarnessMode::Full] {
            assert_eq!(entry(claude, mode, false), host("host", false));
            // Codex is made to ask about every call, so the chat's card answers `ask`.
            assert_eq!(entry(codex, mode, false), host("deny", true));
            // An ACP agent asks only about what it chooses to.
            assert_eq!(entry("acp-gemini", mode, false), (None, false));
        }
        // A side request has no chat screening it.
        assert_eq!(entry(claude, HarnessMode::Build, true), (None, false));
        crate::mcp::TEST_STORE.with(|store| *store.borrow_mut() = None);
    }

    #[test]
    fn claude_gets_stdio_and_http_servers_under_safe_names() {
        let text = claude_config(&[stdio("my server"), http("remote"), stdio("my server")])
            .expect("config");
        let value: Value = serde_json::from_str(&text).expect("json");
        let servers = &value["mcpServers"];
        assert_eq!(servers["my_server"]["type"], "stdio");
        assert_eq!(servers["my_server"]["env"]["TOKEN"], "secret");
        assert_eq!(servers["my_server_2"]["command"], "node");
        assert_eq!(servers["remote"]["type"], "http");
        assert_eq!(servers["remote"]["headers"]["Authorization"], "Bearer abc");
        assert!(claude_config(&[]).is_none());
    }

    #[test]
    fn codex_gets_one_override_key_per_server() {
        let config = codex_config(&[stdio("files"), http("remote")]).expect("config");
        assert_eq!(config["mcp_servers.files"]["command"], "node");
        assert_eq!(config["mcp_servers.files"]["args"][0], "server.js");
        assert_eq!(config["mcp_servers.remote"]["url"], "https://mcp.test/v1");
        assert_eq!(
            config["mcp_servers.remote"]["http_headers"]["Authorization"],
            "Bearer abc"
        );
        assert!(codex_config(&[]).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn the_temp_file_is_private_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let path = {
            let file = TempConfig::create("{\"mcpServers\":{}}").expect("create");
            let mode = std::fs::metadata(file.path())
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
            assert_eq!(
                std::fs::read_to_string(file.path()).expect("read"),
                "{\"mcpServers\":{}}"
            );
            file.path().to_path_buf()
        };
        assert!(!path.exists());
    }

    #[test]
    fn configured_servers_load_from_the_data_folder_except_in_plan_mode() {
        let dir = std::env::temp_dir().join(format!("lumen-mcp-load-{}", std::process::id()));
        let cwd = dir.join("work");
        std::fs::create_dir_all(&cwd).expect("dirs");
        std::fs::write(
            dir.join("mcp.json"),
            r#"{"mcpServers":{"home":{"command":"home-server","args":["a"]}}}"#,
        )
        .expect("write");
        let mut request = crate::agentproto::testkit::request(HarnessMode::Build, None);
        request.cwd = cwd;
        request.mcp_servers = vec![stdio("plugin")];
        let names = |servers: Vec<McpServerConfig>| -> Vec<String> {
            servers.into_iter().map(|s| s.name).collect()
        };
        let build = names(servers_in(Some(&dir), &request));
        assert!(build.contains(&"home".to_owned()));
        assert!(build.contains(&"plugin".to_owned()));
        request.mode = HarnessMode::Plan;
        assert_eq!(names(servers_in(Some(&dir), &request)), ["plugin"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
