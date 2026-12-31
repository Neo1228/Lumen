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
    sign_in_server_with(|_| {}, || {})
}

/// [`sign_in_server`] whose metadata `change` edits, and which calls `before_token` before it
/// hands out a token.
fn sign_in_server_with(
    change: impl Fn(&mut Value) + Send + Sync + 'static,
    before_token: impl Fn() + Send + Sync + 'static,
) -> FakeHttp {
    FakeHttp::start(move |request| {
        let origin = format!("http://{}", request.header("host").unwrap_or("127.0.0.1"));
        match request.path.as_str() {
            "/mcp" => HttpResponse::status_json(401, &json!({"error": "unauthorized"})),
            "/.well-known/oauth-protected-resource/mcp" => HttpResponse::json(&json!({
                "resource": format!("{origin}/mcp"),
                "authorization_servers": [origin],
            })),
            "/.well-known/oauth-authorization-server" => {
                let mut doc = json!({
                    "issuer": origin,
                    "authorization_endpoint": format!("{origin}/authorize"),
                    "token_endpoint": format!("{origin}/token"),
                    "registration_endpoint": format!("{origin}/register"),
                    "code_challenge_methods_supported": ["S256"],
                    "authorization_response_iss_parameter_supported": true
                });
                change(&mut doc);
                HttpResponse::json(&doc)
            }
            "/register" => HttpResponse::json(&json!({"client_id": "client-1"})),
            "/token" => {
                before_token();
                HttpResponse::json(&json!({
                    "access_token": "access-1", "expires_in": 3600
                }))
            }
            _ => HttpResponse::status_json(404, &json!({})),
        }
    })
}

/// Ask the server at `url` whether it wants a sign-in.
fn probed(name: &str, url: &str) -> (State, TestDir) {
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
    (state, dir)
}

/// Start the sign-in of `url` and answer the redirect with `answer` after the `state`.
fn redirect_back(name: &str, url: &str, answer: &str) -> (State, TestDir) {
    let (mut state, dir) = probed(name, url);
    answer_redirect(&mut state, answer);
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") != McpAuth::SigningIn
    });
    (state, dir)
}

/// Start the sign-in, which asks nothing, and send the browser back with `answer` after the
/// `state`.
fn answer_redirect(state: &mut State, answer: &str) {
    state.mcp_sign_in("tracker");
    send_browser_back(state, 1, answer);
}

/// Wait for the sign-in page number `pages` and send the browser back from it.
fn send_browser_back(state: &mut State, pages: usize, answer: &str) {
    wait_for(state, |state| {
        assert!(state.confirm_state().is_none(), "nothing is asked");
        state.mcp_opened_pages().len() == pages
    });
    let page = state.mcp_opened_pages()[pages - 1].clone();
    // The authorization URL carries the resource it asks a token for.
    assert!(page.contains("&resource="));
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

/// Whether the sign-in is asking about its hosts.
fn asks(state: &State) -> bool {
    state
        .confirm_state()
        .is_some_and(|confirm| matches!(confirm.kind, ConfirmKind::McpSignInHosts))
}

/// A server whose sign-in page is on another host, and whose token endpoint is where `token`
/// says. It does not promise `iss`.
fn through_another_host(token: &Arc<Mutex<Option<String>>>) -> (FakeHttp, FakeHttp) {
    let other = sign_in_server();
    let page = format!("{}/authorize", other.url());
    let token = Arc::clone(token);
    let server = sign_in_server_with(
        move |doc| {
            doc["authorization_endpoint"] = json!(page);
            doc["authorization_response_iss_parameter_supported"] = json!(false);
            if let Some(url) = &*token.lock().unwrap() {
                doc["token_endpoint"] = json!(url);
            }
        },
        || {},
    );
    (server, other)
}

#[test]
fn a_sign_in_through_another_host_is_asked_about_until_the_hosts_are_known() {
    let token = Arc::new(Mutex::new(None));
    let (server, other) = through_another_host(&token);
    let url = format!("{}/mcp", server.url());
    let (mut state, dir) = probed("mcp-other-host", &url);
    let data = dir.join("data");
    state.mcp_sign_in("tracker");
    wait_for(&mut state, asks);
    let body = state.confirm_state().unwrap().body.clone();
    assert!(
        body.starts_with(&format!("The access token will be sent to {url}. ")),
        "{body}"
    );
    let page = format!("Sign-in page: {}/", other.url());
    assert!(body.contains(&page), "{body}");
    assert!(!body.contains("issues the token"), "its own: {body}");
    assert!(state.mcp_opened_pages().is_empty(), "asked first");
    state.confirm_accept();
    // Such a server sends no `iss`, and the person let it.
    send_browser_back(&mut state, 1, "&code=c1");
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") == McpAuth::SignedIn
    });

    // The same hosts are known now.
    state.mcp_sign_out("tracker");
    state.mcp_sign_in("tracker");
    send_browser_back(&mut state, 2, "&code=c1");
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") == McpAuth::SignedIn
    });

    // Another token host is not.
    state.mcp_sign_out("tracker");
    let third = sign_in_server();
    *token.lock().unwrap() = Some(format!("{}/token", third.url()));
    state.mcp_sign_in("tracker");
    wait_for(&mut state, asks);
    let body = state.confirm_state().unwrap().body.clone();
    let line = format!("issues the token: {}/token", third.url());
    assert!(body.contains(&line), "{body}");
    state.confirm_cancel();
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") == McpAuth::NeedsSignIn
    });
    assert!(third.requests().is_empty());
    assert_eq!(state.mcp_opened_pages().len(), 2);
    assert!(lumen_bots::tool_oauth::load_records(&data).is_empty());
}

/// An earlier build signed in without asking. Its token is not used, and Settings says so.
#[test]
fn a_stored_sign_in_nobody_approved_wants_a_new_one() {
    let (server, other) = through_another_host(&Arc::default());
    let url = format!("{}/mcp", server.url());
    let (mut state, dir) = probed("mcp-stored-unapproved", &url);
    let data = dir.join("data");
    let record = lumen_bots::tool_oauth::ToolOAuthRecord {
        server: url.clone(),
        issuer: server.url(),
        authorization_endpoint: format!("{}/authorize", other.url()),
        token_endpoint: format!("{}/token", server.url()),
        registration_endpoint: format!("{}/register", server.url()),
        access_token: "access-0".to_owned(),
        ..Default::default()
    };
    lumen_bots::tool_oauth::save_record(&data, &record).unwrap();
    state.mcp_auth_probe();
    assert_eq!(state.mcp_auth("tracker"), McpAuth::Unapproved);
    assert!(lumen_bots::tool_oauth::usable_token(&data, &url, 0).is_none());
    state.mcp_sign_in("tracker");
    wait_for(&mut state, asks);
    state.confirm_accept();
    send_browser_back(&mut state, 1, "&code=c1");
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") == McpAuth::SignedIn
    });
    state.mcp_auth_probe();
    assert_eq!(state.mcp_auth("tracker"), McpAuth::SignedIn);
    let token = lumen_bots::tool_oauth::usable_token(&data, &url, 0).unwrap();
    assert_eq!(token.access_token, "access-1");
}

#[test]
fn a_sign_in_whose_hosts_are_declined_sends_nothing() {
    let (server, other) = through_another_host(&Arc::default());
    let url = format!("{}/mcp", server.url());
    let (mut state, dir) = probed("mcp-declined", &url);
    for by_row in [false, true] {
        state.mcp_sign_in("tracker");
        wait_for(&mut state, asks);
        let worker = state.mcp_sign_in_worker().expect("a sign-in");
        if by_row {
            state.mcp_sign_in_cancel();
            assert!(!asks(&state), "the question goes with it");
        } else {
            state.confirm_cancel();
        }
        wait_for(&mut state, |state| {
            state.mcp_auth("tracker") == McpAuth::NeedsSignIn
        });
        assert!(wait_until(|| worker.strong_count() == 0), "it ends");
    }
    assert!(!state.mcp_auth_pending());
    assert!(state.mcp_opened_pages().is_empty());
    let sent = server.requests();
    assert!(
        sent.iter()
            .all(|r| r.path != "/token" && r.path != "/register")
    );
    assert!(other.requests().is_empty());
    assert!(!dir.join("data").join("tool-oauth-hosts.json").exists());
}

/// Knowing the hosts does not let an answer of another issuer through.
#[test]
fn an_approved_host_still_answers_for_itself() {
    let (evil, victim) = through_another_host(&Arc::default());
    let url = format!("{}/mcp", evil.url());
    let (mut state, dir) = probed("mcp-mixed-up", &url);
    state.mcp_sign_in("tracker");
    wait_for(&mut state, asks);
    state.confirm_accept();
    let issuer = victim.url().replace(':', "%3A").replace('/', "%2F");
    send_browser_back(&mut state, 1, &format!("&code=victims-code&iss={issuer}"));
    wait_for(&mut state, |state| {
        state.mcp_auth("tracker") != McpAuth::SigningIn
    });
    let McpAuth::Failed(reason) = state.mcp_auth("tracker") else {
        panic!("{:?}", state.mcp_auth("tracker"));
    };
    assert!(reason.contains("issuer mismatch"), "{reason}");
    assert!(evil.requests().iter().all(|r| r.path != "/token"));
    assert!(lumen_bots::tool_oauth::load_records(&dir.join("data")).is_empty());
}

#[test]
fn an_error_in_the_redirect_is_shown_short_and_visible() {
    let server = sign_in_server();
    let issuer = server.url().replace(':', "%3A").replace('/', "%2F");
    let answer = format!(
        "&iss={issuer}&error=denied%0A%E2%80%AE{}",
        "x".repeat(5_000)
    );
    let url = format!("{}/mcp", server.url());
    let (state, _dir) = redirect_back("mcp-long-error", &url, &answer);
    let McpAuth::Failed(reason) = state.mcp_auth("tracker") else {
        panic!("{:?}", state.mcp_auth("tracker"));
    };
    assert!(reason.contains("denied ‹U+202E›xxx"), "{reason}");
    assert!(reason.chars().count() < 400, "{}", reason.len());
}

#[test]
fn a_sign_in_cancelled_during_the_token_exchange_leaves_no_token() {
    let (asked, waits) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    let server = sign_in_server_with(
        |_| {},
        move || {
            let _ = asked.send(());
            let _ = released.lock().map(|gate| gate.recv());
        },
    );
    let url = format!("{}/mcp", server.url());
    let issuer = server.url().replace(':', "%3A").replace('/', "%2F");
    let (mut state, dir) = probed("mcp-cancel-late", &url);
    answer_redirect(&mut state, &format!("&code=c1&iss={issuer}"));
    waits
        .recv_timeout(CEILING)
        .expect("the token was asked for");
    let worker = state.mcp_sign_in_worker().expect("a sign-in");
    state.mcp_sign_in_cancel();
    assert_eq!(state.mcp_auth("tracker"), McpAuth::NeedsSignIn);
    release.send(()).expect("release");
    assert!(wait_until(|| worker.strong_count() == 0), "it ends");
    assert!(lumen_bots::tool_oauth::load_records(&dir.join("data")).is_empty());
}

#[test]
fn a_browser_that_does_not_start_ends_the_sign_in_at_once() {
    let server = sign_in_server();
    let url = format!("{}/mcp", server.url());
    let (mut state, _dir) = probed("mcp-no-browser", &url);
    state.app.settings_ui.mcp.auth.browser = settings::mcp_auth::Browser(|_| false);
    state.mcp_sign_in("tracker");
    wait_for(&mut state, |state| !state.mcp_opened_pages().is_empty());
    let McpAuth::Failed(reason) = state.mcp_auth("tracker") else {
        panic!("{:?}", state.mcp_auth("tracker"));
    };
    assert!(reason.contains("could not be opened"), "{reason}");
    assert!(!state.mcp_auth_pending(), "nothing waits for a redirect");
}
