use super::*;

/// Whether gate hooks or the administrator's rules have to see the agent's calls before they
/// run. The agent is then kept asking in every mode, and Lumen answers for the unattended ones.
pub(super) fn keeps_asking(gates: &Gates, mode: HarnessMode) -> bool {
    mode != HarnessMode::Plan
        && (gates.screens_calls() || lumen_common::admin_policy::current().restricts_tools())
}

/// The arguments the agent is started with: full access is not granted on the command line when
/// its calls have to be screened.
pub(in crate::agentproto) fn launch_args(agent: &AcpAgent, request: &ChatRequest) -> Vec<String> {
    let mode = if keeps_asking(&Gates::for_turn(request), request.mode) {
        HarnessMode::Build
    } else {
        request.mode
    };
    agent.quirks.args_for(&agent.args, mode)
}

/// The session mode to switch to when the current one approves calls by itself: `Some(None)` when
/// the agent offers none that asks.
pub(super) fn asking_mode(session: &Value) -> Option<Option<String>> {
    const UNATTENDED: [&str; 7] = [
        "bypass",
        "yolo",
        "full",
        "accept",
        "autoedit",
        "auto_edit",
        "auto-edit",
    ];
    let unattended = |id: &str| {
        let id = id.to_ascii_lowercase();
        id == "auto" || UNATTENDED.iter().any(|needle| id.contains(needle))
    };
    let current = session.pointer("/modes/currentModeId")?.as_str()?;
    if !unattended(current) {
        return None;
    }
    let ids: Vec<&str> = session
        .pointer("/modes/availableModes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|mode| mode.get("id").and_then(Value::as_str))
        .collect();
    // `ask` comes last: some agents use it for a read-only question mode.
    let named = ["default", "normal", "ask"]
        .iter()
        .find_map(|wanted| ids.iter().find(|id| id.eq_ignore_ascii_case(wanted)));
    let other = ids.iter().find(|id| {
        let lower = id.to_ascii_lowercase();
        !unattended(&lower) && !lower.contains("plan") && !lower.contains("read")
    });
    Some(named.or(other).map(|id| (*id).to_string()))
}

/// The files a tool call says it touches: its raw input, its locations and its diffs.
pub(super) fn call_files(call: &Value) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut add = |value: Option<&Value>| {
        if let Some(path) = value.and_then(Value::as_str)
            && !path.trim().is_empty()
            && !files.iter().any(|known| known == path)
        {
            files.push(path.to_string());
        }
    };
    let input = call.get("rawInput");
    for key in ["path", "file_path", "filePath", "abs_path"] {
        add(input.and_then(|input| input.get(key)));
    }
    for item in input
        .and_then(|input| input.get("paths"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        add(Some(item));
    }
    for list in ["locations", "content"] {
        for item in call
            .get(list)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            add(item.get("path"));
        }
    }
    files
}

/// The command a call's raw input runs, as one line.
pub(super) fn raw_command(input: &Value) -> Option<String> {
    match input.get("command")? {
        Value::String(command) => Some(command.clone()),
        Value::Array(words) => Some(
            words
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    }
}

/// The name the gate rules know a call by: its kind where the protocol gives one that changes
/// something, since agents name these tools each their own way.
pub(super) fn gate_name<'a>(kind: &str, command: Option<&str>, name: &'a str) -> &'a str {
    match kind {
        "execute" => "run_command",
        _ if command.is_some() => "run_command",
        "edit" => "edit",
        "delete" => "delete",
        "move" => "move",
        _ => name,
    }
}

/// Whether the environment the agent is started with sets `name`.
pub(super) fn env_set(agent: &AcpAgent, name: &str) -> bool {
    agent
        .env
        .iter()
        .any(|(key, value)| key == name && !value.trim().is_empty())
        || lumen_common::proc::login_env::var(name).is_ok_and(|value| !value.trim().is_empty())
}

/// What the agent said it supports in `initialize`.
#[derive(Clone, Debug, Default)]
pub(super) struct AgentCaps {
    pub(super) load_session: bool,
    pub(super) resume: bool,
    /// `session/new` accepts `additionalDirectories`.
    pub(super) additional_directories: bool,
    pub(super) image: bool,
    /// `session/options` answers before a session exists.
    pub(super) options: bool,
    /// `session/set_title` renames a stored session.
    pub(super) set_title: bool,
    /// `auth/status` says whether the user has to sign in first.
    pub(super) auth_status: bool,
    pub(super) auth_methods: Vec<String>,
}

pub(super) fn parse_caps(result: &Value) -> AgentCaps {
    let caps = result.get("agentCapabilities").unwrap_or(&Value::Null);
    let advertised = |pointer| caps.pointer(pointer).is_some_and(|v: &Value| !v.is_null());
    AgentCaps {
        options: advertised("/sessionCapabilities/options"),
        set_title: advertised("/sessionCapabilities/title"),
        auth_status: advertised("/auth/status"),
        load_session: caps
            .get("loadSession")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        resume: caps
            .pointer("/sessionCapabilities/resume")
            .is_some_and(|v| !v.is_null()),
        additional_directories: caps
            .pointer("/sessionCapabilities/additionalDirectories")
            .is_some_and(|v| !v.is_null()),
        image: caps
            .pointer("/promptCapabilities/image")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        auth_methods: result
            .get("authMethods")
            .and_then(Value::as_array)
            .map(|methods| {
                methods
                    .iter()
                    .filter(|method| {
                        matches!(
                            method.get("type").and_then(Value::as_str),
                            None | Some("agent")
                        )
                    })
                    .filter_map(|method| method.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

pub(super) fn client_capabilities() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": {"readTextFile": true, "writeTextFile": true},
            "terminal": true,
            "elicitation": {"form": {}},
            // Each of these lets the agent send updates this client handles.
            "session": {"notices": {}, "compaction": {}, "configOptions": {"boolean": {}}},
            "plan": {},
            "subagents": {},
        },
        "clientInfo": {"name": "lumen", "title": "Lumen", "version": env!("CARGO_PKG_VERSION")},
    })
}

/// Chat-card name for an ACP tool kind.
pub(super) fn tool_name(kind: &str, name: Option<&str>) -> String {
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    match kind {
        "read" => "read_file",
        "edit" => "edit",
        "delete" => "delete",
        "move" => "move",
        "search" => "search_files",
        "execute" => "run_command",
        "think" => "think",
        "fetch" => "web_fetch",
        "switch_mode" => "switch_mode",
        _ => "tool",
    }
    .to_string()
}

pub(super) fn status_of(raw: &str) -> ToolStatus {
    match raw {
        "completed" => ToolStatus::Done,
        "failed" => ToolStatus::Error,
        _ => ToolStatus::Running,
    }
}
