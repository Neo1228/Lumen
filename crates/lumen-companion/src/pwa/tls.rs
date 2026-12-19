//! Built-in local HTTPS for network-reachable companion binds.
//!
//! A network bind gets a local certificate authority (valid 10 years) and a leaf certificate
//! (valid 397 days, reissued inside a 30-day renewal window or when a host is missing from its
//! SAN list). Everything lives under `<data dir>/companion-tls/` with owner-only permissions.
//! The leaf SHA-256 fingerprint is exposed through `/api/tls`, encoded in the pairing QR code
//! and shown in Settings so the phone can verify the certificate before pairing.

use std::net::{IpAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256,
};
use rustls::ServerConfig;
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::store::fsio::{read_capped, write_private_atomic};
use super::types::CompanionConfig;

/// Directory under the data dir holding the CA, leaf and metadata.
const TLS_DIR_NAME: &str = "companion-tls";
const CA_CERT_FILE: &str = "ca.pem";
const CA_KEY_FILE: &str = "ca-key.pem";
const LEAF_CERT_FILE: &str = "cert.pem";
const LEAF_KEY_FILE: &str = "key.pem";
const META_FILE: &str = "meta.json";
const CA_DAYS: u64 = 3650;
const LEAF_DAYS: u64 = 397;
const RENEW_WINDOW_SECS: u64 = 30 * 86_400;
const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_HOSTS: usize = 32;

/// How the companion listener is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsMode {
    /// Plain HTTP: loopback, or an explicit `--insecure-http` opt-in on a network address.
    Http,
    /// Built-in TLS with a local CA and leaf certificate.
    Https,
    /// Plain HTTP on loopback behind an HTTPS reverse proxy (`--tls-proxy`).
    Proxy,
}

impl TlsMode {
    /// Stable name used by `/api/tls` and the Settings pane.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Proxy => "https-proxy",
        }
    }

    /// True when this listener itself encrypts the connection.
    pub const fn encrypted(self) -> bool {
        matches!(self, Self::Https)
    }
}

/// TLS state shared by every connection of a running server.
#[derive(Debug)]
pub(crate) struct TlsContext {
    pub mode: TlsMode,
    pub acceptor: Option<Arc<ServerConfig>>,
    /// Lowercase SHA-256 hex of the leaf certificate DER.
    pub fingerprint: Option<String>,
    pub ca_fingerprint: Option<String>,
    pub ca_pem: Option<String>,
    pub not_after_unix: Option<u64>,
}

impl TlsContext {
    fn plain(mode: TlsMode) -> Self {
        Self {
            mode,
            acceptor: None,
            fingerprint: None,
            ca_fingerprint: None,
            ca_pem: None,
            not_after_unix: None,
        }
    }

    /// Resolve the mode from the bind and flags, then load or create the local certificates.
    pub(crate) fn resolve(config: &CompanionConfig) -> Result<Self, String> {
        let mode = mode_for(config);
        // A certificate fetched with `tailscale cert` is publicly trusted: serve it directly
        // instead of the local CA, so phones need no profile install.
        if !config.insecure_http
            && !config.tls_proxy
            && !crate::companion::is_loopback(&config.bind)
            && let Some(context) = Self::tailscale_cert(&config.data_dir)?
        {
            return Ok(context);
        }
        if mode != TlsMode::Https {
            return Ok(Self::plain(mode));
        }
        let hosts = certificate_hosts(&config.bind);
        Self::local(&config.data_dir, &hosts, now_unix())
    }

    /// Built-in HTTPS from the `tailscale cert` files under the data dir, when both exist.
    fn tailscale_cert(data_dir: &Path) -> Result<Option<Self>, String> {
        if !crate::tailscale::has_cert(data_dir) {
            return Ok(None);
        }
        let (cert_path, key_path) = crate::tailscale::cert_files(data_dir);
        let cert_pem = read_text(&cert_path)
            .ok_or_else(|| format!("could not read {}", cert_path.display()))?;
        let key_pem =
            read_text(&key_path).ok_or_else(|| format!("could not read {}", key_path.display()))?;
        let cert_der = pem_to_der(&cert_pem, "CERTIFICATE")?;
        let key = private_key_der(&key_pem)?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server_config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|err| format!("tls protocol versions: {err}"))?
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(cert_der.clone())], key)
            .map_err(|err| format!("tls certificate: {err}"))?;
        Ok(Some(Self {
            mode: TlsMode::Https,
            acceptor: Some(Arc::new(server_config)),
            fingerprint: Some(sha256_hex(&cert_der)),
            ca_fingerprint: None,
            ca_pem: None,
            not_after_unix: None,
        }))
    }

    /// Load or create the CA and leaf under `data_dir`, using `now_unix` for validity checks.
    pub(crate) fn local(data_dir: &Path, hosts: &[String], now_unix: u64) -> Result<Self, String> {
        let dir = tls_dir(data_dir);
        lumen_core::fsutil::ensure_private_dir(&dir)
            .map_err(|err| format!("could not create {}: {err}", dir.display()))?;

        let ca_pem = read_text(&dir.join(CA_CERT_FILE));
        let ca_key_pem = read_text(&dir.join(CA_KEY_FILE));
        let leaf_pem = read_text(&dir.join(LEAF_CERT_FILE));
        let leaf_key_pem = read_text(&dir.join(LEAF_KEY_FILE));
        let meta = read_meta(&dir.join(META_FILE));

        let mut existing_ca: Option<(String, String, String)> = None;
        if let (Some(ca_pem), Some(ca_key_pem)) = (ca_pem.clone(), ca_key_pem.clone())
            && let Ok(ca_fp) = parse_ca(&ca_pem)
            && KeyPair::from_pem(&ca_key_pem).is_ok()
        {
            existing_ca = Some((ca_pem, ca_key_pem, ca_fp));
        }

        let valid_leaf = match (&leaf_pem, &leaf_key_pem, &meta) {
            (Some(cert), Some(key), Some(meta)) => {
                let required_present = required_hosts_present(hosts, &meta.hosts);
                let fresh = now_unix.saturating_add(RENEW_WINDOW_SECS) < meta.not_after_unix
                    && now_unix.saturating_add(60) >= meta.not_before_unix;
                required_present
                    && fresh
                    && pem_to_der(cert, "CERTIFICATE").is_ok()
                    && pem_to_der(key, "PRIVATE KEY").is_ok()
                    && existing_ca.is_some()
            }
            _ => false,
        };

        if valid_leaf {
            let Some((ca_pem, _, _)) = existing_ca.as_ref() else {
                return Err("tls state inconsistent".into());
            };
            let Some(meta) = meta.as_ref() else {
                return Err("tls metadata missing".into());
            };
            let leaf_pem = leaf_pem.clone().unwrap_or_default();
            let leaf_key_pem = leaf_key_pem.clone().unwrap_or_default();
            if let Ok(context) = Self::build(
                &leaf_pem,
                &leaf_key_pem,
                ca_pem,
                meta.fingerprint.clone(),
                meta.ca_fingerprint.clone(),
                meta.not_after_unix,
            ) {
                return Ok(context);
            }
        }

        // Reissue the leaf: keep a valid CA, otherwise create a new one.
        let (ca_pem, ca_key_pem, ca_fp) = if let Some(ca) = existing_ca {
            ca
        } else {
            let (pem, key_pem, fp) = generate_ca(now_unix)?;
            write_private_atomic(&dir.join(CA_CERT_FILE), pem.as_bytes())?;
            write_private_atomic(&dir.join(CA_KEY_FILE), key_pem.as_bytes())?;
            (pem, key_pem, fp)
        };

        let leaf_hosts = merge_hosts(hosts, meta.as_ref().map(|meta| meta.hosts.as_slice()));
        let ca_key = KeyPair::from_pem(&ca_key_pem).map_err(|err| format!("ca key: {err}"))?;
        let issuer_params = ca_params()?;
        let issuer = Issuer::from_params(&issuer_params, ca_key);
        let leaf = issue_leaf(&issuer, &leaf_hosts, now_unix)?;
        write_private_atomic(&dir.join(LEAF_CERT_FILE), leaf.pem.as_bytes())?;
        write_private_atomic(&dir.join(LEAF_KEY_FILE), leaf.key_pem.as_bytes())?;
        let meta = CertMeta {
            version: 1,
            hosts: leaf_hosts,
            fingerprint: leaf.fingerprint.clone(),
            ca_fingerprint: ca_fp.clone(),
            not_before_unix: leaf.not_before_unix,
            not_after_unix: leaf.not_after_unix,
        };
        let meta_text =
            serde_json::to_string_pretty(&meta).map_err(|err| format!("meta json: {err}"))?;
        write_private_atomic(&dir.join(META_FILE), meta_text.as_bytes())?;

        Self::build(
            &leaf.pem,
            &leaf.key_pem,
            &ca_pem,
            leaf.fingerprint,
            ca_fp,
            leaf.not_after_unix,
        )
    }

    fn build(
        leaf_pem: &str,
        leaf_key_pem: &str,
        ca_pem: &str,
        fingerprint: String,
        ca_fingerprint: String,
        not_after_unix: u64,
    ) -> Result<Self, String> {
        let cert_der = pem_to_der(leaf_pem, "CERTIFICATE")?;
        let key_der = pem_to_der(leaf_key_pem, "PRIVATE KEY")?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|err| format!("tls protocol versions: {err}"))?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert_der)],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der)),
            )
            .map_err(|err| format!("tls certificate: {err}"))?;
        Ok(Self {
            mode: TlsMode::Https,
            acceptor: Some(Arc::new(config)),
            fingerprint: Some(fingerprint),
            ca_fingerprint: Some(ca_fingerprint),
            ca_pem: Some(ca_pem.to_owned()),
            not_after_unix: Some(not_after_unix),
        })
    }
}

/// Decide the listener mode. `tls_proxy` and `insecure_http` are explicit; a network bind
/// without either gets built-in TLS; loopback stays plain HTTP (a secure context already).
pub(crate) fn mode_for(config: &CompanionConfig) -> TlsMode {
    if config.tls_proxy {
        TlsMode::Proxy
    } else if config.insecure_http || crate::companion::is_loopback(&config.bind) {
        TlsMode::Http
    } else {
        TlsMode::Https
    }
}

/// Hosts the leaf must cover: loopback names, the concrete bind address when there is one,
/// and the routed LAN IPv4 when bound to a wildcard address.
pub(crate) fn certificate_hosts(bind: &str) -> Vec<String> {
    let mut hosts = vec![
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
        "::1".to_owned(),
        "lumen.local".to_owned(),
    ];
    let host = bind_host(bind);
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !ip.is_unspecified() {
            hosts.push(ip.to_string());
        } else if let Some(lan) = lan_ipv4() {
            hosts.push(lan.to_string());
        }
    } else if let Some(lan) = lan_ipv4() {
        hosts.push(lan.to_string());
    }
    if let Some(name) = system_hostname() {
        hosts.push(name);
    }
    normalize_hosts(hosts)
}

fn bind_host(bind: &str) -> &str {
    let host = bind.rsplit_once(':').map_or(bind, |(host, _)| host);
    host.trim_start_matches('[').trim_end_matches(']')
}

/// Best-effort routed LAN IPv4, same socket trick as the pairing URL.
fn lan_ipv4() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

fn system_hostname() -> Option<String> {
    let raw = std::env::var("HOSTNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())?;
    let name = raw.trim().split('.').next().unwrap_or("").to_owned();
    let valid = !name.is_empty()
        && name.len() <= 63
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
        && !name.starts_with('-')
        && !name.ends_with('-');
    valid.then_some(name)
}

fn normalize_hosts(mut hosts: Vec<String>) -> Vec<String> {
    hosts.sort();
    hosts.dedup();
    hosts.truncate(MAX_HOSTS);
    hosts
}

fn required_hosts_present(required: &[String], stored: &[String]) -> bool {
    required.iter().all(|host| stored.contains(host))
}

fn merge_hosts(required: &[String], stored: Option<&[String]>) -> Vec<String> {
    let mut all = required.to_vec();
    if let Some(stored) = stored {
        all.extend(stored.iter().cloned());
    }
    normalize_hosts(all)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CertMeta {
    version: u32,
    hosts: Vec<String>,
    fingerprint: String,
    ca_fingerprint: String,
    not_before_unix: u64,
    not_after_unix: u64,
}

fn read_text(path: &Path) -> Option<String> {
    let bytes = read_capped(path, MAX_FILE_BYTES)?;
    String::from_utf8(bytes).ok()
}

fn read_meta(path: &Path) -> Option<CertMeta> {
    let text = read_text(path)?;
    let meta: CertMeta = serde_json::from_str(&text).ok()?;
    (meta.version == 1).then_some(meta)
}

fn parse_ca(pem: &str) -> Result<String, String> {
    let der = pem_to_der(pem, "CERTIFICATE")?;
    Ok(sha256_hex(&der))
}

struct LeafMaterial {
    pem: String,
    key_pem: String,
    fingerprint: String,
    not_before_unix: u64,
    not_after_unix: u64,
}

/// Issuer parameters for the local CA; reload rebuilds the same distinguished name and usages
/// from the stored CA key so leaves signed after a restart verify against the stored CA.
fn ca_params() -> Result<CertificateParams, String> {
    let mut params =
        CertificateParams::new(Vec::<String>::new()).map_err(|err| format!("ca params: {err}"))?;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::OrganizationName, "Lumen");
    params
        .distinguished_name
        .push(DnType::CommonName, "Lumen Companion Local CA");
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    Ok(params)
}

fn generate_ca(now_unix: u64) -> Result<(String, String, String), String> {
    let today = now_unix / 86_400;
    let from = day_parts(today.saturating_sub(1));
    let until = day_parts(today.saturating_add(CA_DAYS));
    let mut params = ca_params()?;
    params.not_before = rcgen::date_time_ymd(from.0, from.1, from.2);
    params.not_after = rcgen::date_time_ymd(until.0, until.1, until.2);
    let key =
        KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(|err| format!("ca key: {err}"))?;
    let cert = params
        .self_signed(&key)
        .map_err(|err| format!("ca certificate: {err}"))?;
    let fp = sha256_hex(cert.der());
    Ok((cert.pem(), key.serialize_pem(), fp))
}

fn issue_leaf(
    issuer: &Issuer<'_, KeyPair>,
    hosts: &[String],
    now_unix: u64,
) -> Result<LeafMaterial, String> {
    let today = now_unix / 86_400;
    let from = day_parts(today.saturating_sub(1));
    let until = day_parts(today.saturating_add(LEAF_DAYS));
    let mut params =
        CertificateParams::new(hosts.to_vec()).map_err(|err| format!("leaf params: {err}"))?;
    params.not_before = rcgen::date_time_ymd(from.0, from.1, from.2);
    params.not_after = rcgen::date_time_ymd(until.0, until.1, until.2);
    let not_before_unix = u64::try_from(params.not_before.unix_timestamp()).unwrap_or(0);
    let not_after_unix = u64::try_from(params.not_after.unix_timestamp()).unwrap_or(0);
    params.is_ca = IsCa::NoCa;
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::OrganizationName, "Lumen");
    params
        .distinguished_name
        .push(DnType::CommonName, "Lumen Companion");
    params.use_authority_key_identifier_extension = true;
    params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key =
        KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(|err| format!("leaf key: {err}"))?;
    let cert = params
        .signed_by(&key, issuer)
        .map_err(|err| format!("leaf certificate: {err}"))?;
    let fingerprint = sha256_hex(cert.der());
    Ok(LeafMaterial {
        pem: cert.pem(),
        key_pem: key.serialize_pem(),
        fingerprint,
        not_before_unix,
        not_after_unix,
    })
}

/// Current Unix time in seconds; a clock before the epoch reads as zero.
pub(crate) fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Convert days since 1970-01-01 into a UTC calendar date (proleptic Gregorian).
fn day_parts(days: u64) -> (i32, u8, u8) {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (
        i32::try_from(y).unwrap_or(1970),
        u8::try_from(m).unwrap_or(1),
        u8::try_from(d).unwrap_or(1),
    )
}

/// Standard base64 with padding.
#[cfg(test)]
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !cleaned.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(cleaned.len() / 4 * 3);
    for quad in cleaned.as_chunks::<4>().0 {
        let mut acc = 0u32;
        let mut padding = 0usize;
        for (index, byte) in quad.iter().enumerate() {
            let value = match byte {
                b'=' => {
                    if index < 2 {
                        return None;
                    }
                    padding += 1;
                    0
                }
                _ => {
                    if padding > 0 {
                        return None;
                    }
                    TABLE.iter().position(|candidate| candidate == byte)? as u32
                }
            };
            acc |= value << (18 - 6 * index);
        }
        if padding > 2 {
            return None;
        }
        let bytes = acc.to_be_bytes();
        out.push(bytes[1]);
        if padding < 2 {
            out.push(bytes[2]);
        }
        if padding < 1 {
            out.push(bytes[3]);
        }
    }
    Some(out)
}

/// A PEM private key in PKCS #8, SEC1 (`EC PRIVATE KEY`) or PKCS #1 (`RSA PRIVATE KEY`) form.
fn private_key_der(pem: &str) -> Result<PrivateKeyDer<'static>, String> {
    if let Ok(der) = pem_to_der(pem, "PRIVATE KEY") {
        return Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der)));
    }
    if let Ok(der) = pem_to_der(pem, "EC PRIVATE KEY") {
        return Ok(PrivateKeyDer::Sec1(PrivateSec1KeyDer::from(der)));
    }
    if let Ok(der) = pem_to_der(pem, "RSA PRIVATE KEY") {
        return Ok(PrivateKeyDer::Pkcs1(PrivatePkcs1KeyDer::from(der)));
    }
    Err("unreadable private key PEM".to_owned())
}

pub(crate) fn pem_to_der(pem: &str, label: &str) -> Result<Vec<u8>, String> {
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let start = pem
        .find(&begin)
        .ok_or_else(|| format!("missing {label} PEM header"))?
        + begin.len();
    let rest = &pem[start..];
    let stop = rest
        .find(&end)
        .ok_or_else(|| format!("missing {label} PEM footer"))?;
    base64_decode(&rest[..stop]).ok_or_else(|| format!("invalid {label} PEM body"))
}

/// SHA-256 of the SubjectPublicKeyInfo inside a DER certificate, base64 (Chrome's SPKI pin list).
#[cfg(test)]
pub(crate) fn spki_sha256_base64(cert_der: &[u8]) -> Option<String> {
    let (tag, tbs_start, tbs_end) = der_tlv(cert_der, 0)?;
    if tag != 0x30 {
        return None;
    }
    let inner = cert_der.get(tbs_start..tbs_end)?;
    let (tag, tbs_content_start, _) = der_tlv(inner, 0)?;
    if tag != 0x30 {
        return None;
    }
    let mut offset = tbs_content_start;
    let mut fields = 0usize;
    while fields < 6 {
        let (tag, start, end) = der_tlv(inner, offset)?;
        // [0] EXPLICIT version is optional before serialNumber.
        if fields == 0 && tag == 0xA0 {
            offset = end;
            continue;
        }
        if fields == 5 {
            // subjectPublicKeyInfo
            let spki = inner.get(offset..end)?;
            let _ = (start, tag);
            let digest = Sha256::digest(spki);
            return Some(base64_encode(&digest));
        }
        offset = end;
        fields += 1;
    }
    None
}

/// Parse one DER TLV at `offset`: returns (tag, content start, next element offset).
#[cfg(test)]
fn der_tlv(bytes: &[u8], offset: usize) -> Option<(u8, usize, usize)> {
    let tag = *bytes.get(offset)?;
    let first = *bytes.get(offset + 1)?;
    let (len, header) = if first & 0x80 == 0 {
        (usize::from(first), 2usize)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 {
            return None;
        }
        let mut len = 0usize;
        for index in 0..count {
            len = (len << 8) | usize::from(*bytes.get(offset + 2 + index)?);
        }
        (len, 2 + count)
    };
    let start = offset.checked_add(header)?;
    let end = start.checked_add(len)?;
    if end > bytes.len() {
        return None;
    }
    Some((tag, start, end))
}

/// Files created under `<data dir>/companion-tls/`.
pub(crate) fn tls_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(TLS_DIR_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Result<crate::test_dir::TestDir, String> {
        crate::test_dir::TestDir::new(&format!("tls-{tag}"))
    }

    #[test]
    fn day_parts_matches_known_dates() {
        assert_eq!(day_parts(0), (1970, 1, 1));
        assert_eq!(day_parts(19_723), (2024, 1, 1));
        assert_eq!(day_parts(20_454), (2026, 1, 1));
    }

    #[test]
    fn base64_round_trips() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"hello world"] {
            let encoded = base64_encode(bytes);
            assert_eq!(base64_decode(&encoded).as_deref(), Some(bytes));
        }
        assert!(base64_decode("not base64!!").is_none());
    }

    #[test]
    fn ca_and_leaf_are_reused_and_rotated_by_expiry() -> Result<(), String> {
        let dir = scratch("rotate")?;
        let hosts = vec!["127.0.0.1".to_owned(), "localhost".to_owned()];
        let now = 1_800_000_000u64;
        let first = TlsContext::local(&dir, &hosts, now)?;
        let fp1 = first.fingerprint.clone().unwrap_or_default();
        let ca1 = first.ca_fingerprint.clone().unwrap_or_default();
        assert!(first.acceptor.is_some());
        assert_eq!(fp1.len(), 64);

        let second = TlsContext::local(&dir, &hosts, now + 60)?;
        assert_eq!(second.fingerprint.as_deref(), Some(fp1.as_str()));
        assert_eq!(second.ca_fingerprint.as_deref(), Some(ca1.as_str()));

        // Past the renewal window the leaf is reissued while the CA stays put.
        let rotated = TlsContext::local(&dir, &hosts, now + LEAF_DAYS * 86_400)?;
        let fp2 = rotated.fingerprint.clone().unwrap_or_default();
        assert_ne!(fp2, fp1);
        assert_eq!(rotated.ca_fingerprint.as_deref(), Some(ca1.as_str()));

        // A new host is added to the SAN list; the leaf changes again.
        let mut more = hosts.clone();
        more.push("192.168.1.50".to_owned());
        let widened = TlsContext::local(&dir, &more, now + LEAF_DAYS * 86_400 + 10)?;
        assert_ne!(widened.fingerprint.as_deref(), Some(fp2.as_str()));
        Ok(())
    }

    #[test]
    fn expired_leaf_is_regenerated_on_load() -> Result<(), String> {
        let dir = scratch("expired")?;
        let hosts = vec!["127.0.0.1".to_owned(), "localhost".to_owned()];
        let now = now_unix();
        let old = TlsContext::local(&dir, &hosts, now.saturating_sub(400 * 86_400))?;
        let old_fp = old.fingerprint.clone().unwrap_or_default();
        let fresh = TlsContext::local(&dir, &hosts, now)?;
        assert_ne!(fresh.fingerprint.as_deref(), Some(old_fp.as_str()));
        assert_eq!(old.ca_fingerprint, fresh.ca_fingerprint);
        Ok(())
    }

    #[test]
    fn private_files_are_owner_only() -> Result<(), String> {
        let dir = scratch("mode")?;
        let hosts = vec!["127.0.0.1".to_owned()];
        let _ = TlsContext::local(&dir, &hosts, 1_800_000_000)?;
        let tls = tls_dir(&dir);
        for name in [
            CA_CERT_FILE,
            CA_KEY_FILE,
            LEAF_CERT_FILE,
            LEAF_KEY_FILE,
            META_FILE,
        ] {
            let path = tls.join(name);
            assert!(path.exists(), "{}", path.display());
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
        Ok(())
    }

    #[test]
    fn corrupt_leaf_regenerates_but_keeps_ca() -> Result<(), String> {
        let dir = scratch("corrupt")?;
        let hosts = vec!["127.0.0.1".to_owned()];
        let now = 1_800_000_000u64;
        let first = TlsContext::local(&dir, &hosts, now)?;
        std::fs::write(tls_dir(&dir).join(LEAF_CERT_FILE), b"garbage")
            .map_err(|err| err.to_string())?;
        let repaired = TlsContext::local(&dir, &hosts, now)?;
        assert_ne!(repaired.fingerprint, first.fingerprint);
        assert_eq!(repaired.ca_fingerprint, first.ca_fingerprint);
        Ok(())
    }

    #[test]
    fn spki_hash_is_stable_and_decodes_to_32_bytes() -> Result<(), String> {
        let dir = scratch("spki")?;
        let hosts = vec!["127.0.0.1".to_owned()];
        let ctx = TlsContext::local(&dir, &hosts, 1_800_000_000)?;
        let pem = ctx.ca_pem.unwrap_or_default();
        let cert_der = pem_to_der(&pem, "CERTIFICATE")?;
        let spki = spki_sha256_base64(&cert_der).ok_or("spki extract")?;
        let decoded = base64_decode(&spki).ok_or("spki base64")?;
        assert_eq!(decoded.len(), 32);
        Ok(())
    }
}
