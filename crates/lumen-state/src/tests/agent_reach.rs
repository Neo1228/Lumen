//! Agent commands, typed model ids, provider key forms and MCP sign-in, end to end through State.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use lumen_bots::fakes::{FakeHttp, HttpResponse};
use lumen_provider::ChatEvent;
use serde_json::{Value, json};

use super::support::*;
use crate::settings::SettingsField;
use crate::*;

/// A chat on an agent CLI backend whose turns are recorded instead of run.
fn agent_chat(tag: &str, provider: &str) -> (State, TestDir, Arc<Mutex<Vec<String>>>) {
    let (mut state, dir) = fresh_state(tag);
    let sent = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&sent);
    assert!(
        state.add_fake_model(provider, "fake-model", move |request, emit| {
            if let (Ok(mut log), Some(last)) = (log.lock(), request.messages.last()) {
                log.push(last.content.clone());
            }
            emit(ChatEvent::Done {
                text: "ok".to_owned(),
            });
        })
    );
    state.models.provider = provider.to_owned();
    state.models.model = "fake-model".to_owned();
    (state, dir, sent)
}

#[test]
fn an_agents_own_slash_command_reaches_the_agent_as_typed() {
    let (mut state, _dir, sent) = agent_chat("slash-forward", "acp-forwarding");
    state.handle_command("/pr-fix 12 now");
    wait_for(&mut state, |_| {
        sent.lock().is_ok_and(|sent| !sent.is_empty())
    });
    assert_eq!(sent.lock().unwrap().as_slice(), ["/pr-fix 12 now"]);
}

#[test]
fn a_provider_without_commands_of_its_own_still_reports_an_unknown_one() {
    let (mut state, _dir, sent) = agent_chat("slash-unknown", "plainfake");
    state.handle_command("/pr-fix");
    assert!(last_system_text(&state).contains("/pr-fix"));
    assert!(sent.lock().unwrap().is_empty());
}

#[test]
fn a_typed_model_id_can_be_picked_and_is_kept() {
    let (mut state, dir, _sent) = agent_chat("custom-model", "plainfake");
    state.palette.picker_query = "vendor/next-model".to_owned();
    let rows = state.filtered_models();
    let typed = rows
        .iter()
        .find(|row| row.provider == "plainfake" && row.id == "vendor/next-model")
        .expect("a row offers the typed id");
    assert!(typed.label.contains("vendor/next-model"));
    state.select_model("plainfake", "vendor/next-model");
    assert_eq!(state.models.model, "vendor/next-model");
    let saved = std::fs::read_to_string(dir.join("data").join("model-catalog.json")).unwrap();
    assert!(saved.contains("vendor/next-model"));
}

#[test]
fn the_add_key_form_saves_the_section_the_provider_reads() {
    let (mut state, _dir) = fresh_state("key-form");
    state.accounts_open_key_form("openai");
    assert_eq!(state.accounts_form_provider(), "openai");
    state.settings_set_text(SettingsField::AccountBaseUrl, "http://127.0.0.1:9/v1");
    state.settings_set_text(SettingsField::AccountKeys, "sk-local");
    state.accounts_save_form();
    let read = |state: &State| -> Value {
        serde_json::from_str(&std::fs::read_to_string(state.accounts_path()).unwrap()).unwrap()
    };
    let saved = read(&state);
    assert_eq!(saved["openai"]["base_url"], "http://127.0.0.1:9/v1");
    assert_eq!(saved["openai"]["api_keys"], json!(["sk-local"]));
    // Removing the only profile of a provider takes its key out of the file.
    let id = state.accounts_rows()[0].id.clone();
    state.accounts_remove(&id);
    state.accounts_remove(&id);
    assert!(read(&state).get("openai").is_none());
}

/// An MCP server that wants sign-in, with its own authorization server. It promises `iss`.
fn sign_in_server() -> FakeHttp {
    FakeHttp::start(|request| {
        let origin = format!("http://{}", request.header("host").unwrap_or("127.0.0.1"));
        match request.path.as_str() {
            "/mcp" => HttpResponse::status_json(401, &json!({"error": "unauthorized"})),
            "/.well-known/oauth-protected-resource/mcp" => HttpResponse::json(&json!({
                "resource": format!("{origin}/mcp"),
                "authorization_servers": [origin],
            })),
            "/.well-known/oauth-authorization-server" => HttpResponse::json(&json!({
                "issuer": origin,
                "authorization_endpoint": format!("{origin}/authorize"),
                "token_endpoint": format!("{origin}/token"),
                "registration_endpoint": format!("{origin}/register"),
                "code_challenge_methods_supported": ["S256"],
                "authorization_response_iss_parameter_supported": true
            })),
            "/register" => HttpResponse::json(&json!({"client_id": "client-1"})),
            "/token" => HttpResponse::json(&json!({
                "access_token": "access-1", "expires_in": 3600
            })),
            _ => HttpResponse::status_json(404, &json!({})),
        }
    })
}

/// Start the sign-in of `url` and answer the redirect with `answer` after the `state`.
fn redirect_back(name: &str, url: &str, answer: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(name);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join(lumen_core::paths::MCP_FILE),
        json!({"mcpServers": {"tracker": {"url": url}}}).to_string(),
    )
    .unwrap();
    state.mcp_reload();
    state.mcp_auth_probe();
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") == McpAuth::NeedsSignIn
    });
    state.mcp_sign_in("tracker");
    wait_for(&mut state, |state| !state.mcp_opened_pages().is_empty());
    // The authorization URL carries the resource it asks a token for.
    assert!(state.mcp_opened_pages()[0].contains("&resource="));
    let page = state.mcp_opened_pages()[0].clone();
    let param = |name: &str| {
        page.split(['?', '&'])
            .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
            .unwrap()
            .replace("%3A", ":")
            .replace("%2F", "/")
    };
    // The browser's redirect back to the app.
    let redirect = param("redirect_uri");
    let address = redirect
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let mut browser = TcpStream::connect(&address).unwrap();
    // One write: `write!` sends pieces, and the server may answer and close between them.
    let request = format!(
        "GET /callback?state={}{answer} HTTP/1.1\r\nHost: {address}\r\n\r\n",
        param("state")
    );
    browser.write_all(request.as_bytes()).unwrap();
    let mut reply = Vec::new();
    let _ = browser.read_to_end(&mut reply);
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") != McpAuth::SigningIn
    });
    (state, dir)
}

#[test]
fn an_mcp_server_that_wants_sign_in_gets_it_in_the_browser() {
    let server = sign_in_server();
    let url = format!("{}/mcp", server.url());
    let issuer = server.url().replace(':', "%3A").replace('/', "%2F");
    let (mut state, dir) = redirect_back("mcp-sign-in", &url, &format!("&code=c1&iss={issuer}"));
    let data = dir.join("data");
    assert_eq!(state.mcp_auth("tracker"), McpAuth::SignedIn);
    let token = lumen_bots::tool_oauth::usable_token(&data, &url, 0).unwrap();
    assert_eq!(token.access_token, "access-1");
    assert_eq!(token.issuer, server.url(), "the record names its issuer");
    state.mcp_sign_out("tracker");
    assert!(lumen_bots::tool_oauth::usable_token(&data, &url, 0).is_none());
}

#[test]
fn a_sign_in_redirect_from_another_issuer_never_reaches_the_token_endpoint() {
    for (case, answer) in [
        ("wrong-iss", "&code=c1&iss=https%3A%2F%2Fother.test"),
        // The server promised `iss`, so a redirect without it is refused too.
        ("no-iss", "&code=c1"),
        // Another server's error text is not shown.
        (
            "wrong-iss-error",
            "&error=marker-text&iss=https%3A%2F%2Fother.test",
        ),
    ] {
        let server = sign_in_server();
        let url = format!("{}/mcp", server.url());
        let (state, dir) = redirect_back(case, &url, answer);
        let McpAuth::Failed(reason) = state.mcp_auth("tracker") else {
            panic!("{case}: {:?}", state.mcp_auth("tracker"));
        };
        assert!(reason.contains("issuer mismatch"), "{case}: {reason}");
        assert!(!reason.contains("marker-text"), "{case}: {reason}");
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request.path != "/token"),
            "{case}"
        );
        assert!(lumen_bots::tool_oauth::load_records(&dir.join("data")).is_empty());
    }
}
