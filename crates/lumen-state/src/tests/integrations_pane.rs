//! Settings > Integrations against loopback stubs: saving and testing accounts, the secret store,
//! scopes and rate limits, device and browser sign-in, and the Privacy migration.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use lumen_common::secrets::SecretStore;
use lumen_integrations::accounts::{AccountBook, Provider, secret_account};
use lumen_integrations::oauth::CodeFlow;

use super::support::{fresh_state, settle};
use crate::State;
use crate::settings::{Chip, SettingsField, SettingsPane};

/// `(method, target substring, status, extra headers, body)`; replies repeat the last matching row.
type Route = (
    &'static str,
    &'static str,
    u16,
    Vec<(&'static str, &'static str)>,
    String,
);

struct Stub {
    base: String,
    seen: Arc<Mutex<Vec<(String, String)>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(routes: Vec<Route>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen2, stop2) = (Arc::clone(&seen), Arc::clone(&stop));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop2.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_owned();
                let target = parts.next().unwrap_or_default().to_owned();
                let mut length = 0usize;
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                if let Ok(mut seen) = seen2.lock() {
                    seen.push((
                        format!("{method} {target}"),
                        String::from_utf8_lossy(&body).into_owned(),
                    ));
                }
                let route = routes
                    .iter()
                    .find(|(m, needle, ..)| *m == method && target.contains(needle));
                let (status, headers, body) = route
                    .map_or((599, Vec::new(), "{}".to_owned()), |r| {
                        (r.2, r.3.clone(), r.4.clone())
                    });
                let mut out = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n");
                for (k, v) in headers {
                    out.push_str(&format!("{k}: {v}\r\n"));
                }
                out.push_str(&format!(
                    "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ));
                let mut stream = reader.into_inner();
                let _ = stream.write_all(out.as_bytes());
            }
        });
        Self { base, seen, stop }
    }

    fn requests(&self) -> Vec<String> {
        self.seen
            .lock()
            .map(|s| s.iter().map(|(r, _)| r.clone()).collect())
            .unwrap_or_default()
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

/// A state whose Integrations pane is loaded (no probe of the real `gh`/`glab`) and whose secrets
/// live in a file store inside the test directory.
fn pane() -> (State, super::support::TestDir) {
    let (mut state, dir) = fresh_state("integrations");
    let store = Arc::new(SecretStore::file_only(&dir.join("data")));
    let ui = &mut state.settings_ui.integrations;
    ui.loaded = true;
    ui.store = Some(store);
    state.show_settings_pane(SettingsPane::Integrations);
    (state, dir)
}

fn fill(state: &mut State, url: &str, token: &str) {
    state.settings_set_text(SettingsField::IntegrationUrl, url);
    state.settings_set_text(SettingsField::IntegrationToken, token);
}

#[test]
fn a_gitea_account_is_tested_then_saved_with_its_token_in_the_secret_store() {
    let stub = Stub::start(vec![(
        "GET",
        "/api/v1/user",
        200,
        vec![],
        r#"{"login":"ada"}"#.into(),
    )]);
    let (mut state, dir) = pane();
    state.integrations_toggle(Provider::Gitea);
    assert_eq!(
        state.integrations().chip(Provider::Gitea),
        Chip::OptionalSetup
    );
    fill(&mut state, &stub.base, "gt-secret-token");
    state.integrations_save(Provider::Gitea);
    settle(&mut state);

    assert_eq!(state.integrations().chip(Provider::Gitea), Chip::Connected);
    assert!(
        state.integrations().note().contains("connected as ada"),
        "{}",
        state.integrations().note()
    );
    assert_eq!(
        state.settings_ui().text(SettingsField::IntegrationToken),
        "",
        "the token field is cleared"
    );
    let book = AccountBook::load(&dir.join("data"));
    let account = book
        .selected(Provider::Gitea)
        .expect("saved account")
        .clone();
    let store = SecretStore::file_only(&dir.join("data"));
    assert_eq!(
        store.get(&secret_account(&account)).unwrap().as_deref(),
        Some("gt-secret-token")
    );
    let book_text = std::fs::read_to_string(dir.join("data").join("integrations.json")).unwrap();
    assert!(
        !book_text.contains("gt-secret-token"),
        "the account book holds no token"
    );
    assert!(
        stub.requests()
            .iter()
            .any(|r| r.starts_with("GET /api/v1/user"))
    );
}

#[test]
fn a_rejected_token_saves_nothing() {
    let stub = Stub::start(vec![(
        "GET",
        "/api/v1/user",
        401,
        vec![],
        r#"{"message":"bad"}"#.into(),
    )]);
    let (mut state, dir) = pane();
    state.integrations_toggle(Provider::Gitea);
    fill(&mut state, &stub.base, "wrong");
    state.integrations_save(Provider::Gitea);
    settle(&mut state);
    assert!(
        state.integrations().note().contains("rejected the token"),
        "{}",
        state.integrations().note()
    );
    assert!(AccountBook::load(&dir.join("data")).accounts.is_empty());
    assert!(
        !dir.join("data").join("secrets.json").exists(),
        "the refused token was never stored"
    );
    assert_eq!(
        state.integrations().chip(Provider::Gitea),
        Chip::OptionalSetup
    );
}

#[test]
fn an_unreachable_host_is_saved_with_a_warning_chip() {
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    let (mut state, dir) = pane();
    state.integrations_toggle(Provider::Gitea);
    fill(&mut state, &closed, "tok");
    state.integrations_save(Provider::Gitea);
    settle(&mut state);
    assert_eq!(
        state.integrations().chip(Provider::Gitea),
        Chip::Unreachable
    );
    assert_eq!(AccountBook::load(&dir.join("data")).accounts.len(), 1);
}

#[test]
fn github_enterprise_shows_scopes_and_the_rate_limit() {
    let stub = Stub::start(vec![(
        "GET",
        "/api/v3/user",
        200,
        vec![
            ("X-OAuth-Scopes", "repo, read:org"),
            ("X-RateLimit-Limit", "5000"),
            ("X-RateLimit-Remaining", "4966"),
            ("X-RateLimit-Reset", "9999999999"),
            ("X-RateLimit-Resource", "core"),
        ],
        r#"{"login":"octocat"}"#.into(),
    )]);
    let (mut state, _dir) = pane();
    state.integrations_toggle(Provider::GitHub);
    fill(&mut state, &stub.base, "ghp_x");
    state.integrations_save(Provider::GitHub);
    settle(&mut state);
    let info = state.integrations().provider(Provider::GitHub);
    assert_eq!(info.user, "octocat");
    assert_eq!(info.scopes, ["repo", "read:org"]);
    assert!(
        info.rate.starts_with("4966/5000 left (core)"),
        "{}",
        info.rate
    );
}

#[test]
fn several_accounts_can_be_added_selected_and_removed() {
    let stub = Stub::start(vec![(
        "GET",
        "/api/v1/user",
        200,
        vec![],
        r#"{"login":"ada"}"#.into(),
    )]);
    let (mut state, dir) = pane();
    state.integrations_toggle(Provider::Gitea);
    fill(&mut state, &stub.base, "t1");
    state.integrations_save(Provider::Gitea);
    settle(&mut state);
    state.integrations_add_another(Provider::Gitea);
    fill(
        &mut state,
        &format!("{}/", stub.base.replace("127.0.0.1", "localhost")),
        "t2",
    );
    state.integrations_save(Provider::Gitea);
    settle(&mut state);
    let rows = state.integrations().accounts(Provider::Gitea);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows[1].selected, "the newest account is selected");
    let first = rows[0].id.clone();
    state.integrations_select(Provider::Gitea, &first);
    settle(&mut state);
    assert!(state.integrations().accounts(Provider::Gitea)[0].selected);
    state.integrations_disconnect(Provider::Gitea);
    let book = AccountBook::load(&dir.join("data"));
    assert_eq!(book.of(Provider::Gitea).count(), 1);
    let store = SecretStore::file_only(&dir.join("data"));
    assert_eq!(
        store.list("integration:gitea:").len(),
        1,
        "the removed account's token is gone"
    );
}

#[test]
fn device_sign_in_polls_the_stub_and_stores_the_access_token() {
    let stub = Stub::start(vec![
        (
            "POST",
            "/login/device/code",
            200,
            vec![],
            r#"{"device_code":"dc","user_code":"ABCD-1234","verification_uri":"https://example.invalid/device","expires_in":600,"interval":1}"#.into(),
        ),
        ("POST", "/login/oauth/access_token", 200, vec![], r#"{"access_token":"gho_device","scope":"repo"}"#.into()),
        ("GET", "/api/v3/user", 200, vec![("X-OAuth-Scopes", "repo")], r#"{"login":"dev"}"#.into()),
    ]);
    let (mut state, dir) = pane();
    state.integrations_toggle(Provider::GitHub);
    state.settings_set_text(SettingsField::IntegrationUrl, &stub.base);
    state.settings_set_text(SettingsField::IntegrationClientId, "Iv1.client");
    state.integrations_device_start(Provider::GitHub);
    settle(&mut state);
    assert_eq!(state.integrations().chip(Provider::GitHub), Chip::Connected);
    assert_eq!(state.integrations().provider(Provider::GitHub).user, "dev");
    assert_eq!(
        state.integrations().opened,
        ["https://example.invalid/device"]
    );
    let book = AccountBook::load(&dir.join("data"));
    let account = book.selected(Provider::GitHub).unwrap().clone();
    let store = SecretStore::file_only(&dir.join("data"));
    assert_eq!(
        store.get(&secret_account(&account)).unwrap().as_deref(),
        Some("gho_device")
    );
    assert!(
        state.integrations().device().is_none(),
        "the code panel closes when sign-in ends"
    );
}

#[test]
fn device_sign_in_needs_a_client_id() {
    let (mut state, _dir) = pane();
    state.integrations_toggle(Provider::GitHub);
    state.integrations_device_start(Provider::GitHub);
    assert!(state.integrations().note().contains("client id"));
    assert!(state.integrations().device().is_none());
}

#[test]
fn linear_browser_sign_in_exchanges_the_code_and_keeps_the_refresh_token() {
    let stub = Stub::start(vec![
        (
            "POST",
            "/oauth/token",
            200,
            vec![],
            r#"{"access_token":"lin_oauth_a","refresh_token":"lin_refresh","expires_in":86399,"scope":"read write"}"#.into(),
        ),
        (
            "POST",
            "/graphql",
            200,
            vec![],
            r#"{"data":{"viewer":{"name":"Ada","email":"a@x","organization":{"id":"o","urlKey":"acme","name":"Acme"}}}}"#.into(),
        ),
    ]);
    let (mut state, dir) = pane();
    let flow = CodeFlow {
        token_url: format!("{}/oauth/token", stub.base),
        ..CodeFlow::linear("client-1")
    };
    state.integrations_oauth_with(flow, stub.base.clone());
    let url = state.integrations().opened[0].clone();
    let query = url.split_once('?').unwrap().1;
    let param = |key: &str| {
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix(&format!("{key}=")))
            .unwrap()
            .to_owned()
    };
    assert_eq!(param("code_challenge_method"), "S256");
    let redirect = param("redirect_uri")
        .replace("%3A", ":")
        .replace("%2F", "/");
    let host = redirect
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let mut browser = std::net::TcpStream::connect(&host).unwrap();
    write!(
        browser,
        "GET /callback?code=auth-code&state={} HTTP/1.1\r\nHost: {host}\r\n\r\n",
        param("state")
    )
    .unwrap();
    let mut sink = String::new();
    let _ = browser.read_to_string(&mut sink);
    settle(&mut state);
    assert_eq!(state.integrations().chip(Provider::Linear), Chip::Connected);
    let book = AccountBook::load(&dir.join("data"));
    let account = book.selected(Provider::Linear).unwrap().clone();
    let store = SecretStore::file_only(&dir.join("data"));
    let key = secret_account(&account);
    assert_eq!(store.get(&key).unwrap().as_deref(), Some("lin_oauth_a"));
    assert_eq!(
        store.get(&format!("{key}:refresh")).unwrap().as_deref(),
        Some("lin_refresh")
    );
    let exchange = stub
        .seen
        .lock()
        .unwrap()
        .iter()
        .find(|(r, _)| r.contains("/oauth/token"))
        .cloned()
        .unwrap();
    assert!(
        exchange.1.contains("code=auth-code") && exchange.1.contains("code_verifier="),
        "{}",
        exchange.1
    );
}

#[test]
fn privacy_moves_plaintext_provider_keys_only_after_a_second_press() {
    let (mut state, dir) = fresh_state("privacy-migrate");
    state.settings_ui.integrations.store =
        Some(Arc::new(SecretStore::file_only(&dir.join("data"))));
    let config = state.accounts_path();
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(
        &config,
        r#"{"opengateway":{"api_keys":["sk-one","sk-two"]}}"#,
    )
    .unwrap();
    state.settings_ui.privacy.plaintext_keys = 2;
    state.privacy_migrate_keys();
    settle(&mut state);
    assert!(
        std::fs::read_to_string(&config).unwrap().contains("sk-one"),
        "the first press only arms the button"
    );
    state.privacy_migrate_keys();
    settle(&mut state);
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(
        !text.contains("sk-one") && text.contains("secret:provider:opengateway.api_keys.0"),
        "{text}"
    );
    let store = SecretStore::file_only(&dir.join("data"));
    assert_eq!(
        store
            .get("provider:opengateway.api_keys.1")
            .unwrap()
            .as_deref(),
        Some("sk-two")
    );
    assert_eq!(
        state.settings_ui().privacy().plaintext_keys,
        0,
        "the pane rescans after the move"
    );
}

#[test]
fn the_pane_lists_every_provider_with_the_reference_chips() {
    let (state, _dir) = pane();
    let ui = state.integrations();
    assert_eq!(ui.chip(Provider::GitHub), Chip::NotInstalled);
    assert_eq!(ui.chip(Provider::GitLab), Chip::NotInstalled);
    assert_eq!(ui.chip(Provider::Bitbucket), Chip::NotConfigured);
    assert_eq!(ui.chip(Provider::AzureDevOps), Chip::NotConfigured);
    assert_eq!(ui.chip(Provider::Gitea), Chip::OptionalSetup);
    assert_eq!(ui.chip(Provider::Linear), Chip::NotConnected);
    assert_eq!(ui.chip(Provider::Jira), Chip::NotConnected);
}
