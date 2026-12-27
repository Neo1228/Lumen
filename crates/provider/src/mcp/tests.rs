use crate::mcp::config::{MAX_SERVERS, parse_mcp_config, parse_mcp_config_value};
use crate::mcp::jsonrpc::{
    Incoming, MAX_HEADER_BYTES, MAX_MESSAGE_BYTES, encode_line, read_message,
};
use crate::mcp::names::{
    MAX_TOOL_NAME_CHARS, disambiguated_name, is_mcp_tool_name, mcp_tool_name, parse_mcp_tool_name,
    sanitize_tool_component,
};
use serde_json::{Value, json};
use std::io::BufReader;

use std::io::Cursor;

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

    let first = disambiguated_name("mcp__a__b", "a", "b");
    let second = disambiguated_name("mcp__a__b", "a", "b.");
    assert!(first.starts_with("mcp__a__b_") && first != second);
    assert_eq!(first, disambiguated_name("mcp__a__b", "a", "b"));
}

#[test]
fn reads_a_batch_of_messages_and_still_skips_bracketed_log_lines() {
    let text = "[info] starting\n[1,2]\n[{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}]\n";
    let mut reader = BufReader::new(text.as_bytes());
    assert_eq!(
        read_message(&mut reader).ok().flatten(),
        msg(json!([{"jsonrpc": "2.0", "id": 1, "result": {}}]))
    );
    assert_eq!(read_message(&mut reader).ok().flatten(), None);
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

mod legacy_workspace_tests {}
