use crate::mcp::config::{
    MAX_SERVERS, discover_mcp_config_paths_with, load_mcp_config_from_paths, parse_mcp_config,
    parse_mcp_config_value,
};
use crate::mcp::jsonrpc::{
    Incoming, MAX_HEADER_BYTES, MAX_MESSAGE_BYTES, MAX_TOOL_OUTPUT_BYTES, PROTOCOL_VERSION,
    encode_line, extract_tool_result, frame_payload, initialize_params, initialized_notification,
    match_response, read_message, request_message, tools_call_params, tools_list_params,
};
use crate::mcp::manager::{openai_tool_definition, parse_tool};
use crate::mcp::names::{
    MAX_TOOL_NAME_CHARS, is_mcp_tool_name, mcp_tool_name, parse_mcp_tool_name,
    sanitize_tool_component, unique_tool_name,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::BufReader;
use std::path::PathBuf;

use std::io::Cursor;

fn temp_root(tag: &str) -> lumen_core::testutil::TestDir {
    lumen_core::testutil::TestDir::with_prefix("lumen-mcp-test", tag).canonical()
}

#[test]
fn parses_mcp_servers_and_top_level_shapes() {
    let wrapped = parse_mcp_config(
        r#"{
            "mcpServers": {
                "alpha": {
                    "command": "node",
                    "args": ["server.js", "--stdio"],
                    "env": {"API_KEY": "x", "MODE": "test"}
                }
            }
        }"#,
    );
    assert!(
        wrapped.warnings.is_empty(),
        "warnings={:?}",
        wrapped.warnings
    );
    assert_eq!(wrapped.servers.len(), 1);
    let server = match wrapped.servers.first() {
        Some(server) => server,
        None => return,
    };
    assert_eq!(server.name, "alpha");
    assert_eq!(server.command, "node");
    assert_eq!(server.args, vec!["server.js", "--stdio"]);
    assert_eq!(server.env.get("API_KEY").map(String::as_str), Some("x"));
    assert_eq!(server.env.get("MODE").map(String::as_str), Some("test"));

    let top_level = parse_mcp_config(r#"{ "beta": { "command": "python3", "args": ["mcp.py"] } }"#);
    assert!(top_level.warnings.is_empty());
    assert_eq!(top_level.servers.len(), 1);
    assert_eq!(
        top_level.servers.first().map(|s| s.name.as_str()),
        Some("beta")
    );
    assert!(
        top_level
            .servers
            .first()
            .is_some_and(|s| s.args == vec!["mcp.py".to_string()])
    );
    assert!(top_level.servers.first().is_some_and(|s| s.env.is_empty()));
}

#[test]
fn rejects_malformed_entries_and_bounds_config() {
    let invalid_json = parse_mcp_config("{ nope");
    assert!(invalid_json.servers.is_empty());
    assert_eq!(invalid_json.warnings.len(), 1);

    let non_object = parse_mcp_config(r#"["a"]"#);
    assert!(non_object.servers.is_empty());
    assert!(!non_object.warnings.is_empty());

    let bad_shape = parse_mcp_config(r#"{"mcpServers": []}"#);
    assert!(bad_shape.servers.is_empty());
    assert!(!bad_shape.warnings.is_empty());

    let malformed = parse_mcp_config(
        r#"{
            "empty_command": {"command": "  "},
            "non_string_args": {"command": "a", "args": [1]},
            "too_many_args": {"command": "a", "args": [0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64]},
            "bad_env": {"command": "a", "env": {"X": 1}},
            "bad_env_key": {"command": "a", "env": {"A=B": "1"}},
            "not_object": "nope",
            "good": {"command": "node", "args": ["srv.js"]}
        }"#,
    );
    assert_eq!(malformed.servers.len(), 1);
    assert_eq!(
        malformed.servers.first().map(|s| s.name.as_str()),
        Some("good")
    );
    assert!(
        malformed.warnings.len() >= 6,
        "warnings={:?}",
        malformed.warnings
    );

    let args: Vec<Value> = (0..65).map(|i| json!(i.to_string())).collect();
    let too_many_args = parse_mcp_config_value(&json!({
        "mcpServers": {"s": {"command": "a", "args": args}}
    }));
    assert!(too_many_args.servers.is_empty());

    let mut env_map = serde_json::Map::new();
    for i in 0..65 {
        env_map.insert(format!("K{i}"), json!("v"));
    }
    let too_many_env = parse_mcp_config_value(&json!({
        "mcpServers": {"s": {"command": "a", "env": env_map}}
    }));
    assert!(too_many_env.servers.is_empty());

    let mut servers = serde_json::Map::new();
    for i in 0..20 {
        servers.insert(
            format!("server{i}"),
            json!({"command": "node", "args": [i.to_string()]}),
        );
    }
    let capped = parse_mcp_config_value(&json!({"mcpServers": servers}));
    assert_eq!(capped.servers.len(), MAX_SERVERS);
    assert!(!capped.warnings.is_empty());
}

#[test]
fn discovers_paths_and_merges_configs_with_priority() {
    let root = temp_root("config");
    let cwd = root.join("workspace");
    let lumen = root.join("lumen");
    if fs::create_dir_all(cwd.join(".lumen")).is_err() || fs::create_dir_all(&lumen).is_err() {
        let _ = fs::remove_dir_all(&root);
        return;
    }
    let local_server = r#"{"mcpServers": {"local": {"command": "node"}}}"#;
    let root_server =
        r#"{"mcpServers": {"rootonly": {"command": "echo"}, "local": {"command": "dup"}}}"#;
    let global_server =
        r#"{"mcpServers": {"global": {"command": "python3"}, "rootonly": {"command": "dup"}}}"#;
    let _ = fs::write(cwd.join(".lumen").join("mcp.json"), local_server);
    let _ = fs::write(cwd.join("mcp.json"), root_server);
    let _ = fs::write(lumen.join("mcp.json"), global_server);

    let paths = discover_mcp_config_paths_with(&cwd, Some(&lumen));
    assert_eq!(paths.len(), 3);
    assert_eq!(
        paths.first().map(PathBuf::as_path),
        Some(cwd.join(".lumen").join("mcp.json").as_path())
    );
    assert_eq!(
        paths.get(1).map(PathBuf::as_path),
        Some(cwd.join("mcp.json").as_path())
    );
    assert_eq!(
        paths.get(2).map(PathBuf::as_path),
        Some(lumen.join("mcp.json").as_path())
    );

    let loaded = load_mcp_config_from_paths(&paths);
    let names: Vec<&str> = loaded.servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["local", "rootonly", "global"]);
    assert_eq!(
        loaded.servers.first().map(|s| s.command.as_str()),
        Some("node")
    );
    assert!(loaded.warnings.iter().any(|w| w.contains("duplicate")));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn sanitizes_and_parses_tool_names() {
    assert_eq!(
        mcp_tool_name("my server", "do.thing"),
        "mcp__my_server__do_thing"
    );
    assert_eq!(mcp_tool_name("srv", "echo"), "mcp__srv__echo");
    assert_eq!(mcp_tool_name("___", "!!!"), "mcp__tool__tool");
    assert_eq!(sanitize_tool_component("a/b c..d", 32), "a_b_c_d");
    assert_eq!(sanitize_tool_component("__foo__bar__", 32), "foo_bar");
    assert_eq!(
        sanitize_tool_component("hello---world", 32),
        "hello---world"
    );
    let long = mcp_tool_name(&"s".repeat(80), &"t".repeat(80));
    assert!(long.chars().count() <= MAX_TOOL_NAME_CHARS);
    assert!(is_mcp_tool_name(&long));
    assert!(is_mcp_tool_name("mcp__a__b"));
    assert!(!is_mcp_tool_name("mcp__"));
    assert!(!is_mcp_tool_name("read_file"));
    assert_eq!(
        parse_mcp_tool_name("mcp__alpha__tool_x"),
        Some(("alpha", "tool_x"))
    );
    assert_eq!(parse_mcp_tool_name("mcp__bad"), None);
    assert_eq!(parse_mcp_tool_name("read_file"), None);

    let used = BTreeSet::from(["mcp__a__b".to_string()]);
    assert_eq!(
        unique_tool_name("mcp__a__b", &used).as_deref(),
        Some("mcp__a__b_2")
    );
}

fn msg(value: Value) -> Option<Incoming> {
    Some(Incoming::Message(value))
}

#[test]
fn reads_newline_delimited_messages_and_survives_noise() {
    let text = [
        r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#,
        "",
        "server log line that is not JSON",
        r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{}}"#,
        "   ",
        "[1,2]",
    ]
    .join("\r\n");
    let mut reader = BufReader::new(Cursor::new(text.into_bytes()));
    assert_eq!(
        read_message(&mut reader),
        Ok(msg(json!({"jsonrpc":"2.0","id":1,"result":{"ok":true}})))
    );
    assert_eq!(
        read_message(&mut reader).map(|next| next.and_then(|incoming| match incoming {
            Incoming::Message(value) => value.get("method").cloned(),
            Incoming::Rejected(_) => None,
        })),
        Ok(Some(json!("notifications/progress")))
    );
    assert_eq!(read_message(&mut reader), Ok(None), "EOF after noise");
    // A final message without a trailing newline is still delivered.
    let mut tail = BufReader::new(Cursor::new(br#"{"id":2}"#.to_vec()));
    assert_eq!(read_message(&mut tail), Ok(msg(json!({"id": 2}))));
    assert_eq!(encode_line("{}"), "{}\n");
}

#[test]
fn a_legacy_content_length_server_is_still_understood() {
    let second =
        frame_payload(r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{}}"#);
    let combined = format!(
        "X-Extra: ignored\r\nContent-Length: {}\r\n\r\n{}{}\n{{\"id\":3}}\n",
        r#"{"id":1}"#.len(),
        r#"{"id":1}"#,
        second
    );
    // The first header line is not `Content-Length`: it is noise, then framing begins.
    let mut reader = BufReader::new(Cursor::new(combined.into_bytes()));
    assert_eq!(read_message(&mut reader), Ok(msg(json!({"id": 1}))));
    let Ok(Some(Incoming::Message(second))) = read_message(&mut reader) else {
        panic!("second framed message");
    };
    assert_eq!(second.get("method"), Some(&json!("notifications/progress")));
    // Framing and lines can alternate on one stream.
    assert_eq!(read_message(&mut reader), Ok(msg(json!({"id": 3}))));
    assert_eq!(read_message(&mut reader), Ok(None));
}

#[test]
fn oversized_and_malformed_messages_are_set_aside_without_losing_sync() {
    // A line over the cap is drained to its newline; the next message is read normally.
    let mut huge = vec![b'{'];
    huge.extend(std::iter::repeat_n(b'a', MAX_MESSAGE_BYTES + 10));
    huge.extend_from_slice(b"\n{\"id\":9}\n");
    let mut reader = BufReader::new(Cursor::new(huge));
    assert!(matches!(
        read_message(&mut reader),
        Ok(Some(Incoming::Rejected(why))) if why.contains("exceeds")
    ));
    assert_eq!(read_message(&mut reader), Ok(msg(json!({"id": 9}))));

    let mut broken = BufReader::new(Cursor::new(b"{\"id\": nope}\n{\"id\":1}\n".to_vec()));
    assert!(matches!(
        read_message(&mut broken),
        Ok(Some(Incoming::Rejected(why))) if why.contains("invalid MCP JSON")
    ));
    assert_eq!(read_message(&mut broken), Ok(msg(json!({"id": 1}))));

    // An oversized Content-Length body is skipped, not allocated.
    let frame = format!(
        "Content-Length: {}\r\n\r\n{}\n{{\"id\":2}}\n",
        MAX_MESSAGE_BYTES + 1,
        "x".repeat(MAX_MESSAGE_BYTES + 1)
    );
    let mut framed = BufReader::new(Cursor::new(frame.into_bytes()));
    assert!(matches!(
        read_message(&mut framed),
        Ok(Some(Incoming::Rejected(_)))
    ));
    assert_eq!(read_message(&mut framed), Ok(msg(json!({"id": 2}))));

    let long_header = format!(
        "Content-Length: 5\r\nX-Long: {}\n\n",
        "a".repeat(MAX_HEADER_BYTES + 10)
    );
    let mut long = BufReader::new(Cursor::new(long_header.into_bytes()));
    assert!(read_message(&mut long).is_err());
    let mut truncated = BufReader::new(Cursor::new(b"Content-Length: 50\r\n\r\n{\"id\"".to_vec()));
    assert!(read_message(&mut truncated).is_err(), "EOF inside a body");
    let mut empty = BufReader::new(Cursor::new(Vec::<u8>::new()));
    assert_eq!(read_message(&mut empty), Ok(None));
}

#[test]
fn constructs_initialize_list_and_call_messages() {
    let init = request_message(1, "initialize", initialize_params());
    assert_eq!(init.get("jsonrpc"), Some(&json!("2.0")));
    assert_eq!(init.get("id"), Some(&json!(1)));
    assert_eq!(init.get("method"), Some(&json!("initialize")));
    assert_eq!(
        init.pointer("/params/protocolVersion"),
        Some(&json!(PROTOCOL_VERSION))
    );
    assert_eq!(
        init.pointer("/params/clientInfo/name"),
        Some(&json!("lumen"))
    );
    assert!(
        init.pointer("/params/capabilities")
            .is_some_and(Value::is_object)
    );

    let initialized = initialized_notification();
    assert!(initialized.get("id").is_none());
    assert_eq!(
        initialized.get("method"),
        Some(&json!("notifications/initialized"))
    );

    let list = request_message(2, "tools/list", tools_list_params(None));
    assert_eq!(list.get("method"), Some(&json!("tools/list")));
    assert_eq!(list.get("params"), Some(&json!({})));
    let paged = request_message(3, "tools/list", tools_list_params(Some("cursor-1")));
    assert_eq!(paged.pointer("/params/cursor"), Some(&json!("cursor-1")));

    let call = request_message(
        4,
        "tools/call",
        tools_call_params("echo", &json!({"text": "hi"})),
    );
    assert_eq!(call.get("method"), Some(&json!("tools/call")));
    assert_eq!(call.pointer("/params/name"), Some(&json!("echo")));
    assert_eq!(call.pointer("/params/arguments/text"), Some(&json!("hi")));
    let non_object = tools_call_params("echo", &json!("nope"));
    assert_eq!(non_object.get("arguments"), Some(&json!({})));
}

#[test]
fn matches_responses_and_extracts_tool_content() {
    let ok = json!({"jsonrpc":"2.0","id":7,"result":{"tools":[]}});
    assert_eq!(match_response(&ok, 7), Some(Ok(json!({"tools": []}))));
    assert_eq!(match_response(&ok, 8), None);

    let notification = json!({"jsonrpc":"2.0","method":"notifications/message","params":{}});
    assert_eq!(match_response(&notification, 7), None);

    let err = json!({"jsonrpc":"2.0","id":7,"error":{"code":-32601,"message":"nope"}});
    match match_response(&err, 7) {
        Some(Err(err)) => {
            let text = err.to_string();
            assert!(text.contains("nope") && text.contains("-32601"));
        }
        other => assert!(other.is_some(), "unexpected response match: {other:?}"),
    }
    let missing = json!({"jsonrpc":"2.0","id":7});
    assert!(matches!(match_response(&missing, 7), Some(Err(_))));

    let text = extract_tool_result(&json!({
        "content": [
            {"type": "text", "text": "line one"},
            {"type": "text", "text": "line two"},
            {"type": "resource", "resource": {"text": "resource text"}},
            {"type": "image", "data": "abc"}
        ]
    }));
    assert_eq!(
        text,
        Ok([
            "line one".to_string(),
            "line two".to_string(),
            "resource text".to_string(),
            "[MCP image content omitted]".to_string(),
        ]
        .join("\n"))
    );
    assert_eq!(
        extract_tool_result(&json!({"content": "plain"})),
        Ok("plain".to_string())
    );
    assert_eq!(
        extract_tool_result(&json!({"content": []})),
        Ok(String::new())
    );
    assert_eq!(
        extract_tool_result(&json!({"content": [{"type":"text","text":"boom"}], "isError": true})),
        Err("boom".to_string().into())
    );
    assert!(extract_tool_result(&json!("bad")).is_err());
    let huge = "x".repeat(MAX_TOOL_OUTPUT_BYTES + 100);
    let Ok(capped) = extract_tool_result(&json!({"content": [{"type":"text","text": huge}]}))
    else {
        return;
    };
    assert!(capped.len() <= MAX_TOOL_OUTPUT_BYTES + 20);
    assert!(capped.contains("truncated"));
}

#[test]
fn parses_tools_into_openai_definitions() {
    let tool = parse_tool(&json!({
        "name": "echo",
        "description": "Echo input",
        "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}
    }));
    let Some(tool) = tool else {
        return;
    };
    assert_eq!(tool.name, "echo");
    assert_eq!(tool.description, "Echo input");
    let def = openai_tool_definition("mcp__srv__echo", &tool.description, &tool.input_schema);
    assert_eq!(def.get("type"), Some(&json!("function")));
    assert_eq!(
        def.pointer("/function/name"),
        Some(&json!("mcp__srv__echo"))
    );
    assert_eq!(
        def.pointer("/function/parameters/type"),
        Some(&json!("object"))
    );
    assert!(parse_tool(&json!({"name": "  "})).is_none());
    let Some(fallback) = parse_tool(&json!({"name": "no_schema"})) else {
        return;
    };
    assert_eq!(fallback.input_schema.get("type"), Some(&json!("object")));
}

#[test]
fn debug_output_hides_credentials_in_env_headers_args_and_url() {
    let config = crate::mcp::McpServerConfig {
        name: "remote".to_owned(),
        command: "server".to_owned(),
        args: vec!["--token=arg-canary".to_owned()],
        env: [("API_KEY".to_owned(), "env-canary".to_owned())].into(),
        url: Some("https://user:url-canary@mcp.invalid/path?x=1".to_owned()),
        headers: [(
            "Authorization".to_owned(),
            "Bearer header-canary".to_owned(),
        )]
        .into(),
    };
    let shown = format!("{config:?}");
    for canary in ["arg-canary", "env-canary", "url-canary", "header-canary"] {
        assert!(!shown.contains(canary), "{canary} leaked: {shown}");
    }
    assert!(
        shown.contains("API_KEY") && shown.contains("Authorization"),
        "{shown}"
    );
    assert!(shown.contains("https://mcp.invalid/path?x=1"), "{shown}");
}

#[test]
fn without_userinfo_only_touches_the_authority() {
    use crate::mcp::config::without_userinfo;
    assert_eq!(without_userinfo("http://a@h:80/p@q"), "http://h:80/p@q");
    assert_eq!(without_userinfo("http://h/p"), "http://h/p");
    assert_eq!(without_userinfo("not a url"), "not a url");
}

mod legacy_workspace_tests {
    use super::*;
    use crate::mcp::config::pending_workspace_mcp_in;

    #[test]
    fn legacy_hearth_mcp_config_applies_only_when_lumen_has_none() {
        let root = temp_root("mcp-legacy");
        let cwd = root.join("workspace");
        let lumen = root.join("lumen");
        assert!(fs::create_dir_all(cwd.join(".hearth")).is_ok());
        assert!(fs::create_dir_all(&lumen).is_ok());
        let legacy_file = cwd.join(".hearth").join("mcp.json");
        assert!(fs::write(&legacy_file, r#"{"mcpServers":{"old":{"command":"node"}}}"#).is_ok());
        let paths = discover_mcp_config_paths_with(&cwd, Some(&lumen));
        assert!(paths.contains(&legacy_file));
        assert_eq!(
            paths.iter().find(|path| path.exists()),
            Some(&legacy_file),
            "the legacy file is the only workspace config read"
        );
        let pending = pending_workspace_mcp_in(&lumen, &cwd).expect("legacy mcp offered");
        assert_eq!(pending.files[0].0, legacy_file);

        let current_file = cwd.join(".lumen").join("mcp.json");
        assert!(fs::create_dir_all(cwd.join(".lumen")).is_ok());
        assert!(
            fs::write(
                &current_file,
                r#"{"mcpServers":{"new":{"command":"node"}}}"#
            )
            .is_ok()
        );
        let paths = discover_mcp_config_paths_with(&cwd, Some(&lumen));
        assert_eq!(paths.iter().find(|path| path.exists()), Some(&current_file));
        assert!(!paths.contains(&legacy_file));
        let _ = fs::remove_dir_all(&root);
    }
}
