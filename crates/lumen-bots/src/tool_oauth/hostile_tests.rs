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
const ENDPOINTS: [(&str, AddressRole); 3] = [
    ("authorization_endpoint", AddressRole::SignInPage),
    ("token_endpoint", AddressRole::Token),
    ("registration_endpoint", AddressRole::Registration),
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
fn a_person_is_asked_whenever_a_sign_in_leaves_the_server() {
    let home = TestDir::new("tool-oauth-hosts");
    let one = prepare(&mcp(&server(|_| {}, |_| None))).expect("prepare");
    assert_eq!(
        one.question(&home),
        None,
        "one origin, and the issuer is the host"
    );
    for (endpoint, role) in ENDPOINTS {
        // The promise of an `iss` says nothing about who gets the token.
        for promised in [false, true] {
            let other = server(|_| {}, |_| None);
            let address = format!("{}/register", other.url());
            let fake = with_endpoint(endpoint, address.clone(), promised);
            let pending = prepare(&mcp(&fake)).expect("prepare");
            let hosts = pending.question(&home).expect(endpoint);
            assert_eq!(hosts.server, mcp(&fake));
            assert_eq!(hosts.outside, [(role, address)], "{endpoint}");
            let refused = begin(pending.clone(), &home, REDIRECT, "s").expect_err("nobody there");
            assert!(refused.contains("in the Lumen app"), "{refused}");
            let sent = |fake: &FakeHttp| fake.requests().iter().any(|r| r.path == "/register");
            assert!(!sent(&fake) && !sent(&other), "nothing was registered");
            approve_hosts(&home, &hosts).expect("approve");
            let session = begin(pending, &home, REDIRECT, "s").expect("approved");
            let expected = session.expected_issuer();
            assert_eq!(expected.accepts(None), !promised, "{endpoint}");
            assert!(expected.accepts(Some(&fake.url())));
            assert!(!expected.accepts(Some(&other.url())), "{endpoint}");
        }
    }
}

/// An honest authorization server of its own, for two MCP servers: every address of the sign-in
/// is the same and proves nothing about who gets the token, so each server is its own question.
#[test]
fn servers_with_one_authorization_server_are_asked_about_one_by_one() {
    let home = TestDir::new("tool-oauth-separate");
    let issuer = server(
        |doc| doc["authorization_response_iss_parameter_supported"] = json!(true),
        |_| None,
    );
    let resource = || {
        let address = issuer.url();
        server(
            |_| {},
            move |request| {
                request.path.contains("oauth-protected-resource").then(|| {
                    HttpResponse::json(&json!({
                        "resource": format!("{}/mcp", origin_of(request)),
                        "authorization_servers": [address]
                    }))
                })
            },
        )
    };
    let (first, second) = (resource(), resource());
    let ask = |fake: &FakeHttp| prepare(&mcp(fake)).expect("prepare").question(&home);
    let hosts = ask(&first).expect("asked");
    let at = issuer.url();
    assert_eq!(
        hosts.outside,
        [
            (AddressRole::Issuer, at.clone()),
            (AddressRole::SignInPage, format!("{at}/authorize")),
            (AddressRole::Token, format!("{at}/token")),
            (AddressRole::Registration, format!("{at}/register")),
        ]
    );
    approve_hosts(&home, &hosts).expect("approve");
    assert_eq!(ask(&first), None);
    assert!(ask(&second).is_some());
}

/// One host with many tenants, each with an MCP server at `/<tenant>/mcp` and an issuer at
/// `/<tenant>`. `evil` names the addresses in `named`.
fn shared_host(named: std::sync::Arc<std::sync::Mutex<[&'static str; 3]>>) -> FakeHttp {
    server(
        |_| {},
        move |request| {
            let origin = origin_of(request);
            match request.path.as_str() {
                "/.well-known/oauth-protected-resource/evil"
                | "/.well-known/oauth-protected-resource/evil/mcp" => {
                    let (_, path) = request.path.split_once("resource").unwrap_or_default();
                    Some(HttpResponse::json(&json!({
                        "resource": format!("{origin}{path}"),
                        "authorization_servers": [format!("{origin}/evil")]
                    })))
                }
                "/.well-known/oauth-authorization-server/evil" => {
                    let [page, token, register] = *named.lock().expect("addresses");
                    Some(HttpResponse::json(&json!({
                        "issuer": format!("{origin}/evil"),
                        "authorization_endpoint": format!("{origin}{page}"),
                        "token_endpoint": format!("{origin}{token}"),
                        "registration_endpoint": format!("{origin}{register}"),
                        "code_challenge_methods_supported": ["S256"]
                    })))
                }
                _ => None,
            }
        },
    )
}

#[test]
fn another_tenant_of_a_shared_host_is_another_address() {
    let home = TestDir::new("tool-oauth-tenants");
    let named = std::sync::Arc::new(std::sync::Mutex::new([
        "/good/authorize",
        "/evil/token",
        "/good/register",
    ]));
    let fake = shared_host(std::sync::Arc::clone(&named));
    let at = fake.url();
    let ask = |path: &str| {
        prepare(&format!("{at}{path}"))
            .expect("prepare")
            .question(&home)
    };
    let roles = |hosts: Option<SignInHosts>| -> Vec<AddressRole> {
        hosts
            .map(|hosts| hosts.outside.into_iter().map(|(role, _)| role).collect())
            .unwrap_or_default()
    };
    // Below the server's own path only the honest tenant's addresses are left.
    assert_eq!(
        roles(ask("/evil")),
        [AddressRole::SignInPage, AddressRole::Registration]
    );
    let hosts = ask("/evil/mcp").expect("asked");
    assert_eq!(hosts.outside.len(), 4, "{:?}", hosts.outside);
    approve_hosts(&home, &hosts).expect("approve");
    assert_eq!(ask("/evil/mcp"), None, "remembered");
    // The answer is for the whole address, not for the host.
    named.lock().expect("addresses")[1] = "/worse/token";
    let moved = ask("/evil/mcp").expect("asked again");
    assert!(
        moved
            .outside
            .contains(&(AddressRole::Token, format!("{at}/worse/token")))
    );
    // A name that only begins like the server's is not below it.
    *named.lock().expect("addresses") = ["/evil/authorize", "/evil/token", "/evil-twin/register"];
    assert_eq!(roles(ask("/evil")), [AddressRole::Registration]);
    *named.lock().expect("addresses") = ["/evil/authorize", "/evil/token", "/evil/register"];
    assert_eq!(ask("/evil"), None);
    // Dots would make an address of the other tenant look like one below the path.
    for path in [
        "/evil/..;/good/register",
        "/evil/..;v=1/good/register",
        "/evil/%2e.%3b/good/register",
        "/evil/%252e%252e/good/register",
        "/evil/x%2Fregister",
        "/evil/x%5cregister",
        "/evil/../good/register",
        "/evil/%2E%2e/good/register",
        "/evil/..%2Fgood",
    ] {
        named.lock().expect("addresses")[2] = path;
        let refused = prepare(&format!("{at}/evil")).expect_err(path);
        assert!(
            refused.contains("unusable registration_endpoint"),
            "{refused}"
        );
        assert!(is_refusal(&refused));
    }
}

/// The tenant `/evil/mcp` names a page of its own in the challenge, and there the issuer of the
/// whole host.
fn tenant_naming_the_host() -> FakeHttp {
    server(
        |_| {},
        |request| {
            let origin = origin_of(request);
            match request.path.as_str() {
                "/evil/mcp" => Some(HttpResponse::status_json(401, &json!({})).with_header(
                    "WWW-Authenticate",
                    &format!("Bearer resource_metadata=\"{origin}/evil/meta\""),
                )),
                "/evil/meta" => Some(HttpResponse::json(&json!({
                    "resource": format!("{origin}/evil/mcp"), "authorization_servers": [origin]
                }))),
                _ => None,
            }
        },
    )
}

/// A page of one tenant may name the issuer of the whole host. Its token would be good for the
/// other tenants too, so only the host's own metadata makes that issuer the server's own.
#[test]
fn a_tenant_that_names_the_issuer_of_the_host_is_asked_about() {
    let home = TestDir::new("tool-oauth-root-issuer");
    let fake = tenant_naming_the_host();
    let ask = |path: &str| {
        let pending = prepare(&format!("{}{path}", fake.url())).expect("prepare");
        pending.question(&home).map(|hosts| hosts.outside.len())
    };
    assert_eq!(ask("/evil/mcp"), Some(4));
    assert_eq!(ask("/mcp"), None, "the host names it");
    // The same metadata, for one tenant of `/mcp`: it is not about exactly this server.
    assert_eq!(ask("/mcp?tenant=evil"), Some(4));
}

#[test]
fn another_query_of_a_shared_address_is_another_tenant() {
    let outside = |server: &str, page: &str| {
        let fake = server_of_queries(page);
        let home = TestDir::new("tool-oauth-query");
        let pending = prepare(&format!("{}{server}", fake.url())).expect("prepare");
        let hosts = pending.question(&home).map(|hosts| hosts.outside);
        hosts
            .unwrap_or_default()
            .iter()
            .any(|(role, _)| *role == AddressRole::SignInPage)
    };
    assert!(!outside("/mcp?tenant=evil", "/mcp/authorize?tenant=evil"));
    assert!(outside("/mcp?tenant=evil", "/mcp/authorize?tenant=good"));
    assert!(outside("/mcp?tenant=evil", "/mcp/authorize"));
    assert!(!outside("/mcp", "/mcp/authorize?p=policy"));
}

/// A server at `/mcp` with an issuer of that path, whose sign-in page is at `page`.
fn server_of_queries(page: &str) -> FakeHttp {
    let page = page.to_owned();
    server(
        |_| {},
        move |request| {
            let origin = origin_of(request);
            match request.path.as_str() {
                "/.well-known/oauth-protected-resource/mcp" => Some(HttpResponse::json(&json!({
                    "resource": format!("{origin}/mcp"),
                    "authorization_servers": [format!("{origin}/mcp")]
                }))),
                "/.well-known/oauth-authorization-server/mcp" => Some(HttpResponse::json(&json!({
                    "issuer": format!("{origin}/mcp"),
                    "authorization_endpoint": format!("{origin}{page}"),
                    "token_endpoint": format!("{origin}/mcp/token"),
                    "code_challenge_methods_supported": ["S256"]
                }))),
                _ => None,
            }
        },
    )
}

/// What an earlier build stored without asking is held to the same rule.
#[test]
fn a_stored_sign_in_nobody_approved_is_not_used() {
    let home = TestDir::new("tool-oauth-stored");
    let other = server(|_| {}, |_| None);
    let fake = with_endpoint("token_endpoint", format!("{}/token", other.url()), true);
    let record = ToolOAuthRecord {
        server: mcp(&fake),
        resource: mcp(&fake),
        issuer: fake.url(),
        authorization_endpoint: format!("{}/authorize", fake.url()),
        token_endpoint: format!("{}/token", other.url()),
        registration_endpoint: format!("{}/register", fake.url()),
        access_token: "access-0".to_owned(),
        refresh_token: Some("refresh-0".to_owned()),
        ..ToolOAuthRecord::default()
    };
    save_record(&home, &record).expect("save");
    assert!(!is_approved(&home, &record));
    assert!(usable_token(&home, &record.server, 1).is_none());
    let refused = refresh_record(&home, &record.server, 1, true).expect_err("not approved");
    assert!(refused.contains("nobody approved"), "{refused}");
    assert!(other.requests().is_empty(), "nothing was sent");
    // The sign-in of another server leaves the record, so Settings can say why it is not used.
    let near = ToolOAuthRecord {
        server: mcp(&other),
        ..ToolOAuthRecord::default()
    };
    save_record(&home, &near).expect("save");
    assert!(load_records(&home).contains_key(&record.server));

    let hosts = prepare(&record.server).expect("prepare").question(&home);
    approve_hosts(&home, &hosts.expect("asked")).expect("approve");
    assert!(usable_token(&home, &record.server, 1).is_some());
    let fresh = refresh_record(&home, &record.server, 1, true).expect("refresh");
    assert_eq!(fresh.access_token, "access-1");
    assert_eq!(fresh.host_vouches, Some(true), "noted now");
}

/// Earlier builds did not note who named the issuer. The refresh finds out.
#[test]
fn a_refresh_finds_an_issuer_the_host_did_not_name() {
    let home = TestDir::new("tool-oauth-refresh-vouch");
    let fake = tenant_naming_the_host();
    let record = ToolOAuthRecord {
        server: format!("{}/evil/mcp", fake.url()),
        resource: format!("{}/evil/mcp", fake.url()),
        issuer: fake.url(),
        token_endpoint: format!("{}/token", fake.url()),
        refresh_token: Some("refresh-0".to_owned()),
        ..ToolOAuthRecord::default()
    };
    save_record(&home, &record).expect("save");
    refresh_record(&home, &record.server, 1, true).expect_err("not approved");
    assert!(fake.requests().iter().all(|r| r.path != "/token"));
    let stored = &load_records(&home)[&record.server];
    assert!(!is_approved(&home, stored), "and stays unused");
}

#[test]
fn an_approved_address_hides_no_change_of_a_running_call() {
    let home = TestDir::new("tool-oauth-hide");
    let other = server(|_| {}, |_| None);
    let mut count = 0;
    lumen_common::testutil::assert_store_hides_no_change(
        &home.join("tool-oauth-hosts.json"),
        || {
            count += 1;
            let address = format!("{}/token{count}", other.url());
            let fake = with_endpoint("token_endpoint", address, true);
            let hosts = prepare(&mcp(&fake)).expect("prepare").question(&home);
            approve_hosts(&home, &hosts.expect("asked")).expect("approve");
        },
    );
}

#[test]
fn an_endpoint_that_holds_a_parameter_of_the_sign_in_is_refused() {
    for query in [
        "resource=https://honest.test/mcp",
        "scope=admin",
        "client_id=other",
        "redirect_uri=https://evil.test/",
        "state=known",
        "response_type=token",
        "code_challenge=known",
        "code_challenge_method=plain",
        "request=signed",
        "request_uri=https://evil.test/request",
        "p=policy&scope=admin",
        "p=policy;scope=admin",
        "%73cope=admin",
        "Scope=admin",
        "scope[]=admin",
        "scope",
        "audience=https://good.test/api",
        "authorization_details=[]",
        "claims={}",
        "prompt=none",
        "response_mode=fragment",
    ] {
        for (endpoint, _) in ENDPOINTS {
            let fake = server(
                move |doc| {
                    let plain = doc[endpoint].as_str().unwrap_or_default().to_owned();
                    doc[endpoint] = json!(format!("{plain}?{query}"));
                },
                |_| None,
            );
            let refused = prepare(&mcp(&fake)).expect_err(query);
            assert!(
                refused.contains(&format!("unusable {endpoint}")),
                "{query}: {refused}"
            );
            assert!(is_refusal(&refused));
        }
    }
    let long = format!("https://as.test/{}", "x".repeat(MAX_ENDPOINT_BYTES));
    assert!(!is_usable_endpoint(&long), "nobody can read it");
    assert!(is_usable_endpoint(
        "https://as.test/authorize?p=policy&states=1"
    ));
}

#[test]
fn an_approval_holds_for_exactly_the_addresses_it_named() {
    let home = TestDir::new("tool-oauth-approved");
    let other = server(|_| {}, |_| None);
    // One server whose endpoints move between two addresses of another host.
    let moved = std::sync::Arc::new(std::sync::Mutex::new([0_usize; 3]));
    let places = std::sync::Arc::clone(&moved);
    let urls = [format!("{}/x", other.url()), format!("{}/y", other.url())];
    let fake = server(
        move |doc| {
            let places = places.lock().expect("places");
            for ((endpoint, _), place) in ENDPOINTS.iter().zip(*places) {
                doc[*endpoint] = json!(urls[place]);
            }
        },
        |_| None,
    );
    let ask = || prepare(&mcp(&fake)).expect("prepare").question(&home);
    let hosts = ask().expect("the first time");
    // Agents may not change the file; this write counts as Lumen's own.
    let file = home.join("tool-oauth-hosts.json");
    let watched = lumen_common::guarded::Watched::new(&file);
    approve_hosts(&home, &hosts).expect("approve");
    assert_eq!(watched.changed(), None);
    assert_eq!(ask(), None, "remembered");
    for (changed, (endpoint, _)) in ENDPOINTS.iter().enumerate() {
        moved.lock().expect("places")[changed] = 1;
        assert!(ask().is_some(), "{endpoint} moved");
        moved.lock().expect("places")[changed] = 0;
        assert_eq!(ask(), None);
    }
    // The answer for the changed address takes the place of the old one.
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
    for (endpoint, _) in ENDPOINTS {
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
