//! What agents offer in their first TLS message, and which certificates they accept.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{ClientConnection, ServerConfig, ServerConnection, StreamOwned};
use rustls_platform_verifier::Verifier;
use ureq::{Proxy, ProxyProtocol};

use super::{Refused, provider_for, refused_host, tls_config_for};
use super::{agent, agent_with_resolver, client_config, client_config_with, provider};
use crate::net_proxy::{apply, direct};
use crate::net_trust::CertOverride;
use crate::testutil::proxy::{open_connect, open_socks5};
use crate::testutil::tls_hello::{
    ClientHello, TLS12, TLS13, capture_client_hello, read_client_hello,
};
use crate::testutil::{CEILING, TestDir, temp_dir};
use crate::web_policy::PinnedResolver;

/// Code point of the X25519MLKEM768 post-quantum key exchange.
const X25519MLKEM768: u16 = 0x11ec;
const DAY: Duration = Duration::from_secs(86_400);

fn assert_offer(hello: &ClientHello) {
    assert!(hello.offers(TLS13), "no TLS 1.3: {hello:04x?}");
    assert!(hello.offers(TLS12), "no TLS 1.2: {hello:04x?}");
    assert_eq!(hello.groups.first(), Some(&X25519MLKEM768), "{hello:04x?}");
    assert_eq!(hello.key_shares.first(), Some(&X25519MLKEM768));
}

fn get(agent: &ureq::Agent, url: String) -> Result<(), ureq::Error> {
    agent.get(url).call().map(|_| ())
}

#[test]
fn a_proxy_capable_agent_offers_tls_1_3() -> Result<(), String> {
    let hello = capture_client_hello(|port| {
        let config = apply(ureq::Agent::config_builder()).build();
        let _ = get(&agent(config), format!("https://127.0.0.1:{port}/"));
    })?;
    assert_offer(&hello);
    Ok(())
}

#[test]
fn a_pinned_agent_offers_tls_1_3() -> Result<(), String> {
    let hello = capture_client_hello(|port| {
        let resolver = PinnedResolver {
            addrs: vec![SocketAddr::from(([127, 0, 0, 1], port))],
        };
        let config = direct(ureq::Agent::config_builder()).build();
        let agent = agent_with_resolver(config, resolver);
        let _ = get(&agent, format!("https://pinned.invalid:{port}/"));
    })?;
    assert_offer(&hello);
    Ok(())
}

/// Answer the proxy's part of the exchange, then read what arrives through the tunnel.
fn tunnelled_hello(
    protocol: ProxyProtocol,
    open: fn(&mut TcpStream) -> std::io::Result<String>,
) -> Result<ClientHello, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().map_err(|err| err.to_string())?;
        stream
            .set_read_timeout(Some(CEILING))
            .map_err(|err| err.to_string())?;
        open(&mut stream).map_err(|err| err.to_string())?;
        read_client_hello(&mut stream)
    });
    let proxy = Proxy::builder(protocol)
        .host("127.0.0.1")
        .port(port)
        .resolve_target(false)
        .build()
        .map_err(|err| err.to_string())?;
    let config = direct(ureq::Agent::config_builder())
        .proxy(Some(proxy))
        .timeout_global(Some(CEILING))
        .build();
    let _ = get(&agent(config), "https://upstream.invalid/".to_owned());
    server
        .join()
        .unwrap_or_else(|_| Err("proxy thread died".into()))
}

#[test]
fn tls_1_3_is_offered_through_http_and_socks_proxies() -> Result<(), String> {
    assert_offer(&tunnelled_hello(ProxyProtocol::Http, open_connect)?);
    assert_offer(&tunnelled_hello(ProxyProtocol::Socks5, open_socks5)?);
    Ok(())
}

/// A private root and an HTTPS server for `127.0.0.1` whose certificate chains to it.
struct PrivateServer {
    root: CertificateDer<'static>,
    root_pem: String,
    port: u16,
    /// What the server read after the handshake; an error when the client gave up.
    served: JoinHandle<Result<String, String>>,
}

impl PrivateServer {
    fn served(self) -> Result<String, String> {
        self.served
            .join()
            .unwrap_or_else(|_| Err("server thread died".into()))
    }
}

fn certificates()
-> Result<(CertificateDer<'static>, String, ServerConfig), Box<dyn std::error::Error>> {
    // Apple refuses certificates that are valid for more than 825 days.
    let valid = |params: &mut CertificateParams| {
        params.not_before = (SystemTime::now() - DAY).into();
        params.not_after = (SystemTime::now() + 30 * DAY).into();
    };
    let mut ca = CertificateParams::new(Vec::<String>::new())?;
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca.distinguished_name
        .push(rcgen::DnType::CommonName, "Lumen test root");
    valid(&mut ca);
    let ca_key = KeyPair::generate()?;
    let ca_cert = ca.self_signed(&ca_key)?;
    let issuer = Issuer::from_params(&ca, &ca_key);

    let mut leaf = CertificateParams::new(vec!["127.0.0.1".to_owned()])?;
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    valid(&mut leaf);
    let leaf_key = KeyPair::generate()?;
    let leaf_cert = leaf.signed_by(&leaf_key, &issuer)?;

    let key = PrivatePkcs8KeyDer::from(leaf_key.serialize_der());
    let mut server = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![leaf_cert.der().clone()], key.into())?;
    server.send_tls13_tickets = 0;
    Ok((ca_cert.der().clone(), ca_cert.pem(), server))
}

fn serve_once() -> Result<PrivateServer, String> {
    let (root, root_pem, config) = certificates().map_err(|err| err.to_string())?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    let served = std::thread::spawn(move || {
        let (socket, _) = listener.accept().map_err(|err| err.to_string())?;
        socket
            .set_read_timeout(Some(CEILING))
            .map_err(|err| err.to_string())?;
        let connection = ServerConnection::new(Arc::new(config)).map_err(|err| err.to_string())?;
        let mut stream = StreamOwned::new(connection, socket);
        let mut request = [0u8; 1024];
        let read = stream.read(&mut request).map_err(|err| err.to_string())?;
        stream
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .map_err(|err| err.to_string())?;
        stream.conn.send_close_notify();
        stream.flush().map_err(|err| err.to_string())?;
        Ok(String::from_utf8_lossy(&request[..read]).into_owned())
    });
    Ok(PrivateServer {
        root,
        root_pem,
        port,
        served,
    })
}

#[test]
fn a_root_passed_in_as_trusted_is_accepted() -> Result<(), String> {
    let server = serve_once()?;
    let verifier = Verifier::new_with_extra_roots([server.root.clone()], provider())
        .map_err(|err| err.to_string())?;
    let config = client_config_with(verifier).map_err(|err| err.to_string())?;
    let name = ServerName::try_from("127.0.0.1").map_err(|err| err.to_string())?;
    let connection =
        ClientConnection::new(Arc::new(config), name).map_err(|err| err.to_string())?;
    let socket = TcpStream::connect(("127.0.0.1", server.port)).map_err(|err| err.to_string())?;
    let mut stream = StreamOwned::new(connection, socket);
    stream
        .write_all(b"GET / HTTP/1.1\r\n\r\n")
        .map_err(|err| err.to_string())?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .map_err(|err| err.to_string())?;
    assert!(reply.starts_with("HTTP/1.1 204"), "{reply}");
    assert_eq!(
        stream.conn.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    let request = server.served()?;
    assert!(request.starts_with("GET / "), "{request}");
    Ok(())
}

#[test]
fn an_unknown_root_is_refused_and_the_text_says_why() -> Result<(), String> {
    let server = serve_once()?;
    let config = apply(ureq::Agent::config_builder())
        .timeout_global(Some(CEILING))
        .build();
    let url = format!("https://127.0.0.1:{}/", server.port);
    let Err(error) = get(&agent(config), url) else {
        return Err("a certificate of an unknown root was accepted".into());
    };
    let text = error.to_string();
    assert_eq!(refused_host(&text), Some("127.0.0.1"), "{text}");
    assert!(text.contains("system's certificate trust"), "{text}");
    let served = server.served();
    assert!(served.is_err(), "a request reached the server: {served:?}");
    client_config().map_err(|err| err.to_string())?;
    Ok(())
}

#[test]
fn the_refused_host_is_read_back_from_a_wrapped_message() {
    let cause = rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer);
    let text = format!("request failed: io: {}", Refused::new("api.test", &cause));
    assert_eq!(refused_host(&text), Some("api.test"));
    assert_eq!(refused_host("io: connection refused"), None);
    let posing = "refused the TLS certificate of <b>pay here</b> (x)";
    assert_eq!(refused_host(posing), None);
}

#[test]
fn certificate_text_is_one_bounded_line() {
    let names = format!("a\u{1b}[2J\nb\u{202e}c{}", "name ".repeat(1000));
    let text = Refused::new("api.test", &names).to_string();
    assert!(!text.contains(['\u{1b}', '\n', '\u{202e}']), "{text:?}");
    assert!(text.len() < 400 && text.contains("..."), "{}", text.len());
}

#[test]
fn the_classical_provider_leaves_out_the_post_quantum_group() -> Result<(), String> {
    let hello = capture_client_hello(|port| {
        let config = direct(ureq::Agent::config_builder())
            .tls_config(tls_config_for(None, provider_for(false)))
            .build();
        let _ = get(&agent(config), format!("https://127.0.0.1:{port}/"));
    })?;
    assert!(hello.offers(TLS13), "{hello:04x?}");
    assert!(!hello.groups.contains(&X25519MLKEM768), "{hello:04x?}");
    assert!(!hello.key_shares.contains(&X25519MLKEM768), "{hello:04x?}");
    Ok(())
}

/// The roots of `SSL_CERT_FILE`, as the override gives them to a real agent.
fn listed(server: &PrivateServer) -> Result<(TestDir, CertOverride), String> {
    let dir = temp_dir("tls-listed-root");
    let file = dir.join("roots.pem");
    std::fs::write(&file, &server.root_pem).map_err(|err| err.to_string())?;
    let replaced = CertOverride {
        file: Some(file),
        dirs: Vec::new(),
    };
    Ok((dir, replaced))
}

fn listed_agent(
    replaced: &CertOverride,
    port: u16,
    proxy: Option<Proxy>,
) -> Result<ureq::Agent, String> {
    let config = direct(ureq::Agent::config_builder())
        .tls_config(tls_config_for(Some(replaced), provider()))
        .proxy(proxy)
        .timeout_global(Some(CEILING))
        .build();
    let resolver = PinnedResolver {
        addrs: vec![SocketAddr::from(([127, 0, 0, 1], port))],
    };
    Ok(agent_with_resolver(config, resolver))
}

#[test]
fn a_listed_root_is_trusted_but_not_for_another_name() -> Result<(), String> {
    let server = serve_once()?;
    let (_dir, replaced) = listed(&server)?;
    let url = format!("https://127.0.0.1:{}/", server.port);
    get(&listed_agent(&replaced, server.port, None)?, url).map_err(|err| err.to_string())?;
    assert!(server.served()?.starts_with("GET / "));

    let server = serve_once()?;
    let (_dir, replaced) = listed(&server)?;
    let url = format!("https://wrong.test:{}/", server.port);
    let Err(error) = get(&listed_agent(&replaced, server.port, None)?, url) else {
        return Err("a certificate for another name was accepted".into());
    };
    let text = error.to_string();
    assert_eq!(refused_host(&text), Some("wrong.test"), "{text}");
    assert!(server.served().is_err());
    Ok(())
}

#[test]
fn a_trusted_root_does_not_excuse_a_wrong_name_on_the_platform_path() -> Result<(), String> {
    let server = serve_once()?;
    let verifier = Verifier::new_with_extra_roots([server.root.clone()], provider())
        .map_err(|err| err.to_string())?;
    let config = client_config_with(verifier).map_err(|err| err.to_string())?;
    let name = ServerName::try_from("wrong.test").map_err(|err| err.to_string())?;
    let mut connection =
        ClientConnection::new(Arc::new(config), name).map_err(|err| err.to_string())?;
    let mut socket =
        TcpStream::connect(("127.0.0.1", server.port)).map_err(|err| err.to_string())?;
    let Err(error) = connection.complete_io(&mut socket) else {
        return Err("a certificate for another name was accepted".into());
    };
    assert!(super::certificate_error(&error).is_some(), "{error}");
    drop(socket);
    assert!(server.served().is_err());
    Ok(())
}

#[test]
fn a_refused_https_proxy_certificate_names_the_proxy() -> Result<(), String> {
    let server = serve_once()?;
    let proxy = Proxy::builder(ProxyProtocol::Https)
        .host("127.0.0.1")
        .port(server.port)
        .build()
        .map_err(|err| err.to_string())?;
    let config = direct(ureq::Agent::config_builder())
        .proxy(Some(proxy))
        .timeout_global(Some(CEILING))
        .build();
    let Err(error) = get(&agent(config), "https://upstream.invalid/".to_owned()) else {
        return Err("an unknown proxy certificate was accepted".into());
    };
    let text = error.to_string();
    assert_eq!(refused_host(&text), Some("127.0.0.1"), "{text}");
    assert!(server.served().is_err());
    Ok(())
}

/// The system verifier reads `SSL_CERT_FILE` on Linux and BSD, so the whole agent path can be
/// given a private root there. The child process carries the variable; this one sets nothing.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn ssl_cert_file_names_the_trusted_roots() -> Result<(), String> {
    const URL: &str = "LUMEN_TEST_TLS_URL";
    if let Ok(url) = crate::proc::login_env::var(URL) {
        let config = apply(ureq::Agent::config_builder()).build();
        return get(&agent(config), url).map_err(|err| err.to_string());
    }
    let server = serve_once()?;
    let dir = crate::testutil::temp_dir("tls-roots");
    let roots = dir.join("roots.pem");
    std::fs::write(&roots, &server.root_pem).map_err(|err| err.to_string())?;
    let this_test = std::env::current_exe().map_err(|err| err.to_string())?;
    let status = crate::proc::command(this_test)
        .args([
            "--exact",
            "net_tls::tests::ssl_cert_file_names_the_trusted_roots",
        ])
        .env(URL, format!("https://127.0.0.1:{}/", server.port))
        .env("SSL_CERT_FILE", &roots)
        .env_remove("SSL_CERT_DIR")
        .status()
        .map_err(|err| err.to_string())?;
    assert!(status.success(), "the child refused the listed root");
    let request = server.served()?;
    assert!(request.starts_with("GET / "), "{request}");
    Ok(())
}
