//! Which addresses a server may send Lumen to.

use super::*;
use crate::fakes::{FakeHttp, HttpResponse};
use serde_json::json;

const PUBLIC: &str = "93.184.216.34";

/// The reach of a server whose name resolves to `ip`.
fn reach_from(ip: &str) -> Reach {
    let ip: IpAddr = ip.parse().expect("address");
    Reach {
        server: Place::of("https://mcp.test/mcp").expect("place"),
        addrs: vec![SocketAddr::new(ip, 443)],
        limit: nearness(ip),
        names: Names::Fixed(
            [
                ("as.test", PUBLIC),
                ("inside.test", "10.0.0.5"),
                ("mapped.test", "::ffff:192.168.1.1"),
                ("nat64.test", "64:ff9b::a00:5"),
                ("nat64-public.test", "64:ff9b::5db8:d822"),
                ("here.test", "127.0.0.1"),
                ("cloud.test", "169.254.169.254"),
                ("both.test", PUBLIC),
                ("both.test", "192.168.0.9"),
            ]
            .map(|(name, ip)| (name.to_owned(), ip.parse().expect("address")))
            .to_vec(),
        ),
    }
}

fn allowed(reach: &Reach, url: &str) -> bool {
    match reach.check(url) {
        Ok(_) => true,
        Err(reason) => {
            assert!(reason.starts_with(TOO_NEAR), "{url}: {reason}");
            false
        }
    }
}

#[test]
fn a_name_counts_as_the_address_it_resolves_to() {
    let public = reach_from(PUBLIC);
    for url in ["https://as.test/x", "https://nat64-public.test/x"] {
        assert!(allowed(&public, url), "{url}");
    }
    for url in [
        "https://inside.test/x",
        "https://mapped.test/x",
        "https://nat64.test/x",
        "https://here.test/x",
        "https://cloud.test/x",
        // One private address among the public ones is enough.
        "https://both.test/x",
        "https://10.0.0.5/x",
        "https://[fd00::1]/x",
        "https://[fe80::1]/x",
        "https://[::1]/x",
        "http://127.0.0.1:8080/x",
    ] {
        assert!(!allowed(&public, url), "{url}");
    }
}

#[test]
fn a_local_server_may_name_what_is_as_near_as_itself() {
    let private = reach_from("192.168.1.20");
    assert!(allowed(&private, "https://inside.test/x"));
    assert!(!allowed(&private, "http://127.0.0.1:8080/x"));
    assert!(!allowed(&private, "https://cloud.test/x"));
    let here = reach_from("127.0.0.1");
    assert!(allowed(&here, "http://127.0.0.1:8080/x"));
    assert!(allowed(&here, "https://inside.test/x"));
}

#[test]
fn a_server_is_as_near_as_its_farthest_address() {
    let reach = Reach::of("http://127.0.0.1:9/mcp").expect("reach");
    assert_eq!(reach.limit, Nearness::Machine);
    // Its own address stays the one that was looked up first.
    let mut public = reach_from(PUBLIC);
    public.names = Names::Fixed(vec![(
        "mcp.test".to_owned(),
        "127.0.0.1".parse().expect("address"),
    )]);
    let (_, addrs) = public.check("https://mcp.test/other").expect("own address");
    assert_eq!(addrs, public.addrs);
}

#[test]
fn an_unknown_name_and_plain_http_are_refused() {
    let public = reach_from(PUBLIC);
    let reason = public.check("https://nowhere.test/x").expect_err("unknown");
    assert_eq!(reason, "cannot find the address of nowhere.test");
    assert!(public.check("http://as.test/x").is_err());
    assert!(public.check("https://as.test/x#part").is_err());
}

/// A server that redirects `/hop` to `target`, and answers anything else.
fn redirecting(target: String) -> FakeHttp {
    FakeHttp::start(move |request| match request.path.as_str() {
        "/hop" => HttpResponse::status_json(302, &json!({})).with_header("Location", &target),
        "/loop" => HttpResponse::status_json(302, &json!({})).with_header("Location", "/loop"),
        "/near" => HttpResponse::status_json(302, &json!({})).with_header("Location", "doc?a=1"),
        _ => HttpResponse::json(&json!({"path": request.path, "query": request.query})),
    })
}

#[test]
fn every_redirect_of_a_document_is_checked() {
    let inner = redirecting(String::new());
    let server = redirecting(format!("{}/secret", inner.url()));
    let mut reach = Reach::of(&server.url()).expect("reach");
    reach.limit = Nearness::Public;
    let hop = format!("{}/hop", server.url());
    let reason = reach.get(&hop).expect_err("refused");
    assert!(reason.starts_with(TOO_NEAR), "{reason}");
    assert!(inner.requests().is_empty());
    // The same redirect is followed for a server on this computer.
    reach.limit = Nearness::Machine;
    assert_eq!(reach.get(&hop).expect("followed").json["path"], "/secret");

    let near = reach.get(&format!("{}/near", server.url())).expect("near");
    assert_eq!(near.json, json!({"path": "/doc", "query": "a=1"}));
    let endless = reach.get(&format!("{}/loop", server.url()));
    assert_eq!(endless.expect_err("endless"), "too many redirects");
}

#[test]
fn a_redirect_target_is_read_from_the_current_address() {
    for (location, target) in [
        ("https://b.test/x", "https://b.test/x"),
        ("//b.test/x", "https://b.test/x"),
        ("/x?u=http://c.test", "https://a.test:1/x?u=http://c.test"),
        ("x#part", "https://a.test:1/dir/x"),
    ] {
        assert_eq!(
            redirected("https://a.test:1/dir/page?q=/z", location).as_deref(),
            Some(target)
        );
    }
    assert_eq!(redirected("https://a.test", ""), None);
}

fn same_origin(one: &str, other: &str) -> bool {
    Place::of(one)
        .zip(Place::of(other))
        .is_some_and(|(one, other)| one.same_origin(&other))
}

#[test]
fn an_origin_is_scheme_host_and_port() {
    assert!(same_origin("https://A.test/x", "https://a.test:443/y"));
    for other in [
        "http://a.test/x",
        "https://a.test:444/x",
        "https://b.a.test/x",
        "https://a.test.evil.test/x",
        "https://a.test/x#part",
        "a.test",
        // A host that only looks like the other one is no host here.
        "https://\u{430}.test/x",
    ] {
        assert!(!same_origin("https://a.test/x", other), "{other}");
    }
}
