//! What the provider agents offer in their first TLS message.

use lumen_common::testutil::tls_hello::{TLS13, capture_client_hello};

use crate::http::{pinned_agent, streaming_agent};

#[test]
fn provider_agents_offer_tls_1_3() -> Result<(), String> {
    let streaming = capture_client_hello(|port| {
        let _ = streaming_agent()
            .get(format!("https://127.0.0.1:{port}/"))
            .call();
    })?;
    println!("streaming agent: {streaming:04x?}");
    let pinned = capture_client_hello(|port| {
        let addrs = [std::net::SocketAddr::from(([127, 0, 0, 1], port))];
        let _ = pinned_agent(|config| config, &addrs)
            .get(format!("https://pinned.invalid:{port}/"))
            .call();
    })?;
    println!("pinned agent: {pinned:04x?}");
    for hello in [streaming, pinned] {
        assert!(hello.offers(TLS13), "{hello:04x?}");
    }
    Ok(())
}
