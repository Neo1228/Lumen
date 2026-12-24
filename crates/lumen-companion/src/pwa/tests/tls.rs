//! Real TLS handshake tests: rustls client against the companion server, certificate pinning,
//! expiry rotation, secure cookies and PWA assets served over HTTPS.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, ServerName};

use super::harness::TempDir;
use crate::pwa::tls::{TlsContext, certificate_hosts, now_unix, pem_to_der, tls_dir};
use crate::pwa::{CompanionConfig, CompanionServer, TlsMode, start};

const TIMEOUT: Duration = Duration::from_secs(5);

struct TlsResponse {
    status: u16,
    body: Vec<u8>,
}

impl TlsResponse {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_slice(&self.body).map_err(|err| format!("json: {err}: {}", self.text()))
    }
}

fn tls_config(ca_der: Vec<u8>) -> Result<Arc<rustls::ClientConfig>, String> {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from(ca_der))
        .map_err(|err| format!("add ca: {err}"))?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|err| format!("protocol versions: {err}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

fn connect_tls(
    port: u16,
    ca_der: Vec<u8>,
) -> Result<rustls::StreamOwned<rustls::ClientConnection, TcpStream>, String> {
    let name = ServerName::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST).into());
    connect_tls_named(port, ca_der, name)
}

fn connect_tls_named(
    port: u16,
    ca_der: Vec<u8>,
    name: ServerName<'static>,
) -> Result<rustls::StreamOwned<rustls::ClientConnection, TcpStream>, String> {
    let config = tls_config(ca_der)?;
    let conn =
        rustls::ClientConnection::new(config, name).map_err(|err| format!("client: {err}"))?;
    let socket = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), TIMEOUT)
        .map_err(|err| format!("connect: {err}"))?;
    socket
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|err| err.to_string())?;
    socket
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|err| err.to_string())?;
    Ok(rustls::StreamOwned::new(conn, socket))
}

fn tls_request(
    port: u16,
    ca_der: Vec<u8>,
    method: &str,
    path: &str,
    extra_headers: &str,
    body: &str,
) -> Result<TlsResponse, String> {
    let mut stream = connect_tls(port, ca_der)?;
    let raw = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: {}\r\n{extra_headers}\r\n{body}",
        body.len()
    );
    stream
        .write_all(raw.as_bytes())
        .map_err(|err| format!("write: {err}"))?;
    stream.flush().map_err(|err| format!("flush: {err}"))?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|err| format!("read: {err}"))?;
    parse_tls_response(&buf)
}

fn parse_tls_response(buf: &[u8]) -> Result<TlsResponse, String> {
    let split = buf
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| format!("missing header end: {}", String::from_utf8_lossy(buf)))?;
    let head = std::str::from_utf8(&buf[..split]).map_err(|err| err.to_string())?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("bad status line: {head}"))?;
    Ok(TlsResponse {
        status,
        body: buf[split + 4..].to_vec(),
    })
}

fn start_tls(dir: &TempDir) -> Result<CompanionServer, String> {
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
    start(CompanionConfig {
        bind: "0.0.0.0:0".to_owned(),
        data_dir: dir.0.clone(),
        workspace,
        insecure_http: false,
        tls_proxy: false,
    })
}

fn ca_der(dir: &TempDir) -> Result<Vec<u8>, String> {
    let path = tls_dir(&dir.0).join("ca.pem");
    let pem = std::fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    pem_to_der(&pem, "CERTIFICATE")
}

fn port_of(server: &CompanionServer) -> u16 {
    server.addr().port()
}

#[test]
fn untrusted_or_wrong_ca_handshake_is_rejected() -> Result<(), String> {
    let dir_a = TempDir::new("tls-a")?;
    let dir_b = TempDir::new("tls-b")?;
    let server_a = start_tls(&dir_a)?;
    let _server_b = start_tls(&dir_b)?;
    let ca_b = ca_der(&dir_b)?;
    let port = port_of(&server_a);

    // No trusted roots at all: the handshake fails before any HTTP bytes flow.
    let empty_roots = rustls::RootCertStore::empty();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|err| err.to_string())?
        .with_root_certificates(empty_roots)
        .with_no_client_auth();
    let conn = rustls::ClientConnection::new(
        Arc::new(config),
        ServerName::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST).into()),
    )
    .map_err(|err| err.to_string())?;
    let socket = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), TIMEOUT)
        .map_err(|err| err.to_string())?;
    socket
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|err| err.to_string())?;
    let mut stream = rustls::StreamOwned::new(conn, socket);
    let failed = stream
        .write_all(b"GET /api/tls HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .and_then(|()| stream.flush())
        .and_then(|()| {
            let mut buf = [0u8; 16];
            stream.read(&mut buf).map(|_| ())
        });
    assert!(failed.is_err(), "handshake without the CA must fail");

    // A different server's CA must not validate this server.
    let wrong = tls_request(port, ca_b, "GET", "/api/tls", "", "");
    assert!(
        wrong.is_err(),
        "certificate from another CA must be rejected"
    );
    Ok(())
}

#[test]
fn expired_certificate_is_regenerated_when_the_server_starts() -> Result<(), String> {
    let dir = TempDir::new("tls-expired")?;
    let hosts = certificate_hosts("0.0.0.0:0");
    let now = now_unix();
    let old = TlsContext::local(&dir.0, &hosts, now.saturating_sub(400 * 86_400))?;
    let old_fp = old.fingerprint.clone().unwrap_or_default();
    let old_ca = old.ca_fingerprint.clone().unwrap_or_default();
    let meta_path = tls_dir(&dir.0).join("meta.json");
    let before: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta_path).map_err(|err| err.to_string())?)
            .map_err(|err| err.to_string())?;
    assert!(before["not_after_unix"].as_u64().unwrap_or(u64::MAX) < now);

    let server = start_tls(&dir)?;
    let fresh_fp = server.tls_fingerprint().ok_or("fresh fingerprint")?;
    assert_ne!(fresh_fp, old_fp);
    let after: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta_path).map_err(|err| err.to_string())?)
            .map_err(|err| err.to_string())?;
    assert!(after["not_after_unix"].as_u64().unwrap_or(0) > now);
    assert_eq!(after["ca_fingerprint"], old_ca);

    let ca = ca_der(&dir)?;
    let info = tls_request(port_of(&server), ca, "GET", "/api/tls", "", "")?;
    assert_eq!(info.status, 200);
    assert_eq!(info.json()?["fingerprint"], fresh_fp);
    Ok(())
}

#[test]
fn tls_files_are_owner_only_under_the_data_dir() -> Result<(), String> {
    let dir = TempDir::new("tls-modes")?;
    let _server = start_tls(&dir)?;
    let tls = tls_dir(&dir.0);
    for name in ["ca.pem", "ca-key.pem", "cert.pem", "key.pem", "meta.json"] {
        let path = tls.join(name);
        assert!(path.exists(), "{} missing", path.display());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .map_err(|err| err.to_string())?
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "{name}: mode {mode:o}");
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&tls)
            .map_err(|err| err.to_string())?
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "tls dir mode {mode:o}");
    }
    Ok(())
}

#[test]
fn wrong_pinned_fingerprint_does_not_match_server_info() -> Result<(), String> {
    let dir = TempDir::new("tls-pin")?;
    let server = start_tls(&dir)?;
    let ca = ca_der(&dir)?;
    let info = tls_request(port_of(&server), ca, "GET", "/api/tls", "", "")?;
    let fingerprint = info.json()?["fingerprint"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let swapped = format!("{:0>64}", "0");
    assert_ne!(swapped, fingerprint);
    let pair = tls_request(port_of(&server), ca_der(&dir)?, "GET", "/pair", "", "")?;
    // The page is localised: it blocks through `failTls` with the served mismatch text.
    let strings = tls_request(
        port_of(&server),
        ca_der(&dir)?,
        "GET",
        "/strings.js",
        "",
        "",
    )?;
    assert!(
        pair.text().contains("failTls(_t('pair.mismatch'")
            && strings.text().contains("Certificate fingerprint mismatch"),
        "pair page must block on a mismatched pinned fingerprint"
    );
    Ok(())
}

#[test]
fn tailscale_cert_files_are_served_directly_on_a_network_bind() -> Result<(), String> {
    use rcgen::{
        BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose,
        IsCa, Issuer, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256,
    };
    use sha2::{Digest, Sha256};
    let dir = TempDir::new("tls-tailscale")?;
    let mut ca_params = CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.distinguished_name = DistinguishedName::new();
    ca_params
        .distinguished_name
        .push(DnType::CommonName, "Remote Test CA");
    ca_params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let ca_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(|e| e.to_string())?;
    let ca_cert = ca_params.self_signed(&ca_key).map_err(|e| e.to_string())?;
    let mut leaf_params =
        CertificateParams::new(vec!["127.0.0.1".to_owned()]).map_err(|e| e.to_string())?;
    leaf_params.is_ca = IsCa::NoCa;
    leaf_params.distinguished_name = DistinguishedName::new();
    leaf_params
        .distinguished_name
        .push(DnType::CommonName, "box.tailnet.test");
    leaf_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let leaf_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(|e| e.to_string())?;
    let issuer = Issuer::from_params(&ca_params, ca_key);
    let leaf = leaf_params
        .signed_by(&leaf_key, &issuer)
        .map_err(|e| e.to_string())?;
    let (cert_path, key_path) = crate::tailscale::cert_files(&dir.0);
    std::fs::create_dir_all(cert_path.parent().ok_or("no cert dir")?).map_err(|e| e.to_string())?;
    std::fs::write(&cert_path, leaf.pem()).map_err(|e| e.to_string())?;
    std::fs::write(&key_path, leaf_key.serialize_pem()).map_err(|e| e.to_string())?;

    let server = start_tls(&dir)?;
    assert_eq!(server.tls_mode(), TlsMode::Https);
    assert!(
        server.ca_url().is_none(),
        "external certificate has no local CA"
    );
    let expected: String = Sha256::digest(leaf.der())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(server.tls_fingerprint(), Some(expected.as_str()));
    let ca = ca_cert.der().to_vec();
    let info = tls_request(port_of(&server), ca.clone(), "GET", "/api/tls", "", "")?;
    assert_eq!(info.status, 200);
    let json = info.json()?;
    assert_eq!(json["mode"], "https");
    assert_eq!(json["fingerprint"], expected.as_str());
    assert!(json["ca_url"].is_null());
    let ca_response = tls_request(port_of(&server), ca, "GET", "/tls/ca.pem", "", "")?;
    assert_eq!(
        ca_response.status, 404,
        "no local CA is served in external cert mode"
    );
    Ok(())
}

#[test]
fn tailscale_cert_files_do_not_change_loopback_serving() -> Result<(), String> {
    let dir = TempDir::new("tls-tailscale-loopback")?;
    let (cert_path, key_path) = crate::tailscale::cert_files(&dir.0);
    std::fs::create_dir_all(cert_path.parent().ok_or("no cert dir")?).map_err(|e| e.to_string())?;
    std::fs::write(&cert_path, "not a certificate").map_err(|e| e.to_string())?;
    std::fs::write(&key_path, "not a key").map_err(|e| e.to_string())?;
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).map_err(|e| e.to_string())?;
    let server = start(CompanionConfig {
        bind: "127.0.0.1:0".to_owned(),
        data_dir: dir.0.clone(),
        workspace,
        insecure_http: false,
        tls_proxy: false,
    })?;
    assert_eq!(server.tls_mode(), TlsMode::Http);
    Ok(())
}
