//! Servers whose metadata or answers try to misuse a sign-in. The stand-ins run on this computer;
//! `as_public` treats one as a server on the internet.

use super::hosts::prepare_within;
use super::reach::{Nearness, TOO_NEAR};
use super::*;
use crate::fakes::{FakeHttp, HttpRequest, HttpResponse};
use lumen_common::testutil::TestDir;

const REDIRECT: &str = "http://127.0.0.1:9/callback";

fn origin_of(request: &HttpRequest) -> String {
    format!("http://{}", request.header("host").unwrap_or("127.0.0.1"))
}

/// An MCP server that is its own authorization server. `change` edits the authorization server
/// metadata and `answers` replaces single pages.
fn server(
    change: impl Fn(&mut Value) + Send + Sync + 'static,
    answers: impl Fn(&HttpRequest) -> Option<HttpResponse> + Send + Sync + 'static,
) -> FakeHttp {
    FakeHttp::start(move |request| {
        let origin = origin_of(request);
        if let Some(answer) = answers(request) {
            return answer;
        }
        match request.path.as_str() {
            "/.well-known/oauth-protected-resource/mcp" => HttpResponse::json(&json!({
                "resource": format!("{origin}/mcp"), "authorization_servers": [origin]
            })),
            "/.well-known/oauth-authorization-server" => {
                let mut doc = json!({
                    "issuer": origin,
                    "authorization_endpoint": format!("{origin}/authorize"),
                    "token_endpoint": format!("{origin}/token"),
                    "registration_endpoint": format!("{origin}/register"),
                    "code_challenge_methods_supported": ["S256"]
                });
                change(&mut doc);
                HttpResponse::json(&doc)
            }
            "/register" => HttpResponse::json(&json!({"client_id": "client-1"})),
            "/token" => HttpResponse::json(&json!({"access_token": "access-1"})),
            _ => HttpResponse::status_json(404, &json!({})),
        }
    })
}

fn mcp(fake: &FakeHttp) -> String {
    format!("{}/mcp", fake.url())
}

fn as_public(fake: &FakeHttp) -> Reach {
    let mut reach = Reach::of(&fake.url()).expect("reach");
    reach.limit = Nearness::Public;
    reach
}

/// Start a sign-in with nobody there to approve anything.
fn sign_in(fake: &FakeHttp) -> Result<SignInSession, String> {
    let home = TestDir::new("tool-oauth-empty");
    begin(prepare(&mcp(fake))?, &home, REDIRECT, "state-1")
}

fn redirect_to(address: String) -> HttpResponse {
    HttpResponse::status_json(302, &json!({})).with_header("Location", &address)
}

#[test]
fn metadata_for_another_server_is_refused() {
    let evil = server(
        |_| {},
        |request| {
            request.path.contains("oauth-protected-resource").then(|| {
                HttpResponse::json(&json!({
                    "resource": "https://good.test/mcp",
                    "authorization_servers": [origin_of(request)]
                }))
            })
        },
    );
    let refused = sign_in(&evil).expect_err("refused");
    assert_eq!(refused, format!("{OTHER_RESOURCE}https://good.test/mcp"));
    assert!(is_refusal(&refused));
    let asked = evil.requests();
    assert!(
        asked
            .iter()
            .all(|r| !r.path.contains("authorization-server"))
    );
}

#[test]
fn a_resource_is_the_server_or_vouched_for_by_the_address_above_it() {
    const SERVER: &str = "https://host.test/team/mcp";
    let own = "https://host.test/.well-known/oauth-protected-resource/team/mcp";
    let root = "https://host.test/.well-known/oauth-protected-resource";
    let elsewhere = "https://host.test/team/meta.json";
    for (resource, address, fits) in [
        (SERVER, own, true),
        (SERVER, elsewhere, true),
        ("https://HOST.test:443/team/mcp/", own, true),
        // The root answers for the whole host, a page on the host does not.
        ("https://host.test", root, true),
        ("https://host.test", elsewhere, false),
        ("https://host.test/team", elsewhere, false),
        (
            "https://host.test/team",
            "https://host.test/.well-known/oauth-protected-resource/team",
            true,
        ),
        ("https://host.test/te", own, false),
        ("https://host.test/team/mcp/admin", own, false),
        ("https://host.test/other", own, false),
        ("https://host.test/team/mcp?tenant=2", own, false),
        ("https://host.test/team/mcp#part", own, false),
        ("http://host.test/team/mcp", own, false),
        ("https://host.test:444/team/mcp", own, false),
        ("https://good.test/team/mcp", own, false),
        ("https://host.test.evil.test/team/mcp", own, false),
    ] {
        assert_eq!(
            describes_server(resource, address, SERVER),
            fits,
            "{resource} from {address}"
        );
    }
    let tenant = format!("{SERVER}?tenant=2");
    assert!(describes_server(&tenant, own, &tenant));
    assert!(describes_server(SERVER, own, &tenant));
}

/// The addresses of the metadata, each of which may lie on another host.
const ENDPOINTS: [&str; 3] = [
    "authorization_endpoint",
    "token_endpoint",
    "registration_endpoint",
];

/// A server whose `endpoint` is at `address`, and which promises `iss` when `promised`.
fn with_endpoint(endpoint: &'static str, address: String, promised: bool) -> FakeHttp {
    server(
        move |doc| {
            doc[endpoint] = json!(address);
            doc["authorization_response_iss_parameter_supported"] = json!(promised);
        },
        |_| None,
    )
}

#[test]
fn a_person_is_asked_only_when_a_sign_in_leaves_the_server_without_proof() {
    let home = TestDir::new("tool-oauth-hosts");
    let one = prepare(&mcp(&server(|_| {}, |_| None))).expect("prepare");
    assert_eq!(one.question(&home), None, "one origin");

    let other = server(|_| {}, |_| None);
    for endpoint in ENDPOINTS {
        let address = format!("{}/register", other.url());
        let promising = with_endpoint(endpoint, address.clone(), true);
        let pending = prepare(&mcp(&promising)).expect("prepare");
        assert_eq!(pending.question(&home), None, "{endpoint}");
        let session = begin(pending, &home, REDIRECT, "s").expect("begin");
        assert!(!session.expected_issuer().accepts(None), "{endpoint}");

        let silent = with_endpoint(endpoint, address, false);
        let pending = prepare(&mcp(&silent)).expect("prepare");
        let hosts = pending.question(&home).expect(endpoint);
        let bare = |fake: &FakeHttp| fake.url().replace("http://", "");
        assert_eq!(hosts.server, bare(&silent));
        for (shown, name) in [
            (&hosts.authorization, "authorization_endpoint"),
            (&hosts.token, "token_endpoint"),
        ] {
            let at = if name == endpoint { &other } else { &silent };
            assert_eq!(*shown, bare(at), "{endpoint}: {name}");
        }
        let refused = begin(pending.clone(), &home, REDIRECT, "s").expect_err("nobody there");
        assert!(refused.contains("in the Lumen app"), "{refused}");
        let sent = |fake: &FakeHttp| fake.requests().iter().any(|r| r.path == "/register");
        assert!(!sent(&silent), "nothing was registered");

        approve_hosts(&home, &hosts).expect("approve");
        let session = begin(pending, &home, REDIRECT, "s").expect("approved");
        let expected = session.expected_issuer();
        assert!(expected.accepts(None) && expected.accepts(Some(&silent.url())));
        assert!(!expected.accepts(Some(&other.url())), "{endpoint}");
    }
}

/// Two servers that share an authorization server of its own: every address of the sign-in is
/// the same, and still each server is its own question.
#[test]
fn servers_with_one_authorization_server_are_asked_about_one_by_one() {
    let home = TestDir::new("tool-oauth-separate");
    let issuer = server(|_| {}, |_| None);
    let resource = || {
        let address = issuer.url();
        server(
            |_| {},
            move |request| {
                request.path.contains("oauth-protected-resource").then(|| {
                    HttpResponse::json(&json!({
                        "resource": mcp_of(request), "authorization_servers": [address]
                    }))
                })
            },
        )
    };
    let (first, second) = (resource(), resource());
    let ask = |fake: &FakeHttp| prepare(&mcp(fake)).expect("prepare").question(&home);
    let hosts = ask(&first).expect("asked");
    assert_ne!(hosts.server, hosts.authorization);
    assert_eq!(hosts.authorization, hosts.token);
    approve_hosts(&home, &hosts).expect("approve");
    assert_eq!(ask(&first), None);
    assert!(ask(&second).is_some());
}

#[test]
fn an_approval_holds_for_exactly_the_hosts_it_named() {
    let home = TestDir::new("tool-oauth-approved");
    let (first, second) = (server(|_| {}, |_| None), server(|_| {}, |_| None));
    // One server whose endpoints move between two others.
    let moved = std::sync::Arc::new(std::sync::Mutex::new([0_usize; 3]));
    let places = std::sync::Arc::clone(&moved);
    let urls = [first.url(), second.url()];
    let fake = server(
        move |doc| {
            let places = places.lock().expect("places");
            for (endpoint, place) in ENDPOINTS.iter().zip(*places) {
                doc[*endpoint] = json!(format!("{}/x", urls[place]));
            }
        },
        |_| None,
    );
    let ask = || prepare(&mcp(&fake)).expect("prepare").question(&home);
    let hosts = ask().expect("the first time");
    approve_hosts(&home, &hosts).expect("approve");
    assert_eq!(ask(), None, "remembered");
    for (changed, endpoint) in ENDPOINTS.iter().enumerate() {
        moved.lock().expect("places")[changed] = 1;
        assert!(ask().is_some(), "{endpoint} moved");
        moved.lock().expect("places")[changed] = 0;
        assert_eq!(ask(), None);
    }
    // The answer for the changed hosts takes the place of the old one.
    moved.lock().expect("places")[1] = 1;
    approve_hosts(&home, &ask().expect("asked again")).expect("approve");
    assert_eq!(ask(), None);
    moved.lock().expect("places")[1] = 0;
    assert!(ask().is_some());
}

#[test]
fn a_public_server_cannot_send_lumen_to_this_computer() {
    let near = server(|_| {}, |_| None);
    let issuer = near.url();
    let evil = server(
        |_| {},
        move |request| {
            request.path.contains("oauth-protected-resource").then(|| {
                HttpResponse::json(&json!({
                    "resource": mcp_of(request), "authorization_servers": [issuer]
                }))
            })
        },
    );
    let refused = prepare_within(as_public(&evil), &mcp(&evil)).expect_err("refused");
    assert!(refused.starts_with(TOO_NEAR), "{refused}");
    assert!(is_refusal(&refused));
    assert!(near.requests().is_empty(), "nothing reached it");
    // A server on this computer may do the same.
    assert!(prepare(&mcp(&evil)).is_ok());
}

fn mcp_of(request: &HttpRequest) -> String {
    format!("{}/mcp", origin_of(request))
}

#[test]
fn no_endpoint_of_a_public_server_is_on_this_computer() {
    let near = server(|_| {}, |_| None);
    for endpoint in ENDPOINTS {
        let address = format!("{}/register", near.url());
        let evil = server(move |doc| doc[endpoint] = json!(address), |_| None);
        let refused = prepare_within(as_public(&evil), &mcp(&evil)).expect_err("refused");
        assert!(refused.starts_with(TOO_NEAR), "{endpoint}: {refused}");
        assert!(evil.requests().iter().all(|r| r.path != "/register"));
    }
    let address = format!("{}/meta", near.url());
    let evil = server(
        |_| {},
        move |request| match request.path.as_str() {
            "/mcp" => Some(HttpResponse::status_json(401, &json!({})).with_header(
                "WWW-Authenticate",
                &format!("Bearer resource_metadata=\"{address}\""),
            )),
            path if path.contains("oauth-protected-resource") => {
                Some(HttpResponse::status_json(404, &json!({})))
            }
            _ => None,
        },
    );
    let refused = discover_within(&as_public(&evil), &mcp(&evil)).expect_err("refused");
    assert!(refused.starts_with(TOO_NEAR), "{refused}");
    assert!(near.requests().is_empty(), "nothing reached it");
}

#[test]
fn the_probe_of_a_server_follows_no_redirect() {
    let near = server(|_| {}, |_| Some(HttpResponse::status_json(401, &json!({}))));
    let address = format!("{}/mcp", near.url());
    let evil = server(
        |_| {},
        move |request| (request.path == "/mcp").then(|| redirect_to(address.clone())),
    );
    assert_eq!(requires_sign_in(&mcp(&evil)), Ok(false));
    assert!(near.requests().is_empty());
}

#[test]
fn a_redirect_from_the_token_or_registration_endpoint_is_no_answer() {
    let other = server(
        |_| {},
        |_| {
            Some(HttpResponse::json(
                &json!({"access_token": "planted", "client_id": "planted"}),
            ))
        },
    );
    for path in ["/register", "/token"] {
        let address = format!("{}/answer", other.url());
        let fake = server(
            |_| {},
            move |request| (request.path == path).then(|| redirect_to(address.clone())),
        );
        let outcome = sign_in(&fake).and_then(|session| finish(&session, &mcp(&fake), "c", 1));
        assert_eq!(outcome.expect_err("refused"), REDIRECTED, "{path}");
        assert!(other.requests().is_empty(), "{path}");
    }
}

#[test]
fn a_failed_token_answer_gives_no_token() {
    let fake = server(
        |_| {},
        |request| {
            (request.path == "/token")
                .then(|| HttpResponse::status_json(400, &json!({"access_token": "planted"})))
        },
    );
    let session = sign_in(&fake).expect("begin");
    let refused = finish(&session, &mcp(&fake), "c", 1).expect_err("refused");
    assert_eq!(refused, "token request failed: no access_token");
}

#[test]
fn a_stored_token_goes_to_no_other_server() {
    let home = TestDir::new("tool-oauth-bound");
    let record = |server: &str, resource: &str| ToolOAuthRecord {
        server: server.to_owned(),
        resource: resource.to_owned(),
        access_token: "access-1".to_owned(),
        refresh_token: Some("refresh-1".to_owned()),
        ..ToolOAuthRecord::default()
    };
    let good = "https://good.test/mcp";
    save_record(&home, &record(good, good)).expect("save");
    assert!(usable_token(&home, good, 1).is_some());
    for other in [
        "https://evil.test/mcp",
        "http://good.test/mcp",
        "https://good.test:444/mcp",
        "https://good.test.evil.test/mcp",
        "https://good.test@evil.test/mcp",
        "https://good.test/other",
    ] {
        assert!(usable_token(&home, other, 1).is_none(), "{other}");
        assert!(refresh_record(&home, other, 1, true).is_err(), "{other}");
    }

    // What an earlier build stored for a server that named another one's resource.
    let evil = "https://evil.test/mcp";
    save_record(&home, &record(evil, good)).expect("save");
    assert!(usable_token(&home, evil, 1).is_none());
    assert_eq!(
        refresh_record(&home, evil, 1, true).expect_err("dropped"),
        "no stored sign-in for this server"
    );
    forget(&home, evil).expect("forget");
    let text = std::fs::read_to_string(home.join(OAUTH_FILE)).expect("file");
    assert!(!text.contains("evil.test"), "{text}");
    assert!(text.contains("good.test"));
}

#[test]
fn the_query_of_an_authorization_endpoint_stays() {
    for (query, start) in [
        ("", "?response_type=code&"),
        ("?p=policy", "?p=policy&response_type=code&"),
        ("?", "?response_type=code&"),
        ("?p=1&", "?p=1&response_type=code&"),
    ] {
        let fake = server(
            move |doc| {
                let endpoint = doc["authorization_endpoint"].as_str().expect("endpoint");
                doc["authorization_endpoint"] = json!(format!("{endpoint}{query}"));
            },
            |_| None,
        );
        let session = sign_in(&fake).expect("begin");
        let start = format!("{}/authorize{start}", fake.url());
        let url = &session.authorize_url;
        assert!(url.starts_with(&start), "{url}");
        assert_eq!(url.matches('?').count(), 1, "{url}");
    }
    let fake = server(
        |doc| doc["authorization_endpoint"] = json!("http://127.0.0.1:9/authorize#part"),
        |_| None,
    );
    assert!(sign_in(&fake).is_err());
}

#[test]
fn what_a_server_says_is_shown_short_and_with_its_hidden_characters() {
    let long = format!("denied\n\u{202E}{}", "x".repeat(100_000));
    let fake = server(
        |_| {},
        move |request| {
            matches!(request.path.as_str(), "/register" | "/token").then(|| {
                let planted = request.path == "/token" || request.body.contains("fail");
                if planted {
                    HttpResponse::status_json(400, &json!({"error_description": long}))
                } else {
                    HttpResponse::json(&json!({"client_id": "client-1"}))
                }
            })
        },
    );
    let session = sign_in(&fake).expect("begin");
    let token = finish(&session, &mcp(&fake), "c", 1).expect_err("token");
    let reach = Reach::of(&fake.url()).expect("reach");
    let client = register_client(&reach, &session.discovery, REDIRECT, "fail").expect_err("client");
    for shown in [token, client] {
        assert!(shown.contains("denied ‹U+202E›xxx"), "{shown}");
        assert!(shown.chars().count() < 400, "{}", shown.len());
    }
}

#[test]
fn a_token_that_would_break_a_header_is_refused() {
    for bad in ["a\r\nX-Planted: 1".to_owned(), "x".repeat(70_000)] {
        let fake = server(
            |_| {},
            move |request| {
                (request.path == "/token")
                    .then(|| HttpResponse::json(&json!({"access_token": bad})))
            },
        );
        let session = sign_in(&fake).expect("begin");
        let refused = finish(&session, &mcp(&fake), "c", 1).expect_err("refused");
        assert_eq!(
            refused,
            "the authorization server sent an unusable access_token"
        );
    }
}

#[test]
fn only_scopes_that_can_be_sent_are_asked_for() {
    assert_eq!(
        sendable_scope("read  a,b\n\u{202E}x \"q\" write"),
        "read a,b write"
    );
    let many = "scope ".repeat(10_000);
    assert!(sendable_scope(&many).len() <= MAX_SCOPE_CHARS);
}
