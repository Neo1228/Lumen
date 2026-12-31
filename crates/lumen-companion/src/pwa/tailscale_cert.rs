//! The certificate `tailscale cert` wrote: served from its files, read again when they change,
//! and renewed while the server runs. Tailscale renews the certificates it serves itself, not
//! those written to files.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use rustls::pki_types::CertificateDer;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;

use super::store::fsio::{read_capped, write_private_atomic};
use super::store::lock;
use super::tls::{pem_to_der, private_key_der, server_provider, sha256_hex};
use crate::tailscale;

const MAX_FILE_BYTES: u64 = 128 * 1024;
/// Holds the expiry time of a certificate that could not be renewed; phones are told.
const FAILED_FILE: &str = "renewal-failed";
/// How often the clock is looked at. A sleeping computer does not count down, so the wall
/// clock decides what is due once it is awake.
const WAKE: Duration = Duration::from_secs(60 * 60);
/// Time between two looks at Tailscale, also after a failure: certificate authorities limit
/// how often one may ask.
const CHECK_SECS: u64 = 12 * 60 * 60;

/// The fingerprint being served. A renewal adds the next one, so a borrow stays good for as
/// long as the server.
#[derive(Debug)]
struct Fingerprints {
    value: String,
    next: OnceLock<Box<Fingerprints>>,
}

impl Fingerprints {
    fn new(value: String) -> Self {
        Self {
            value,
            next: OnceLock::new(),
        }
    }

    fn newest(&self) -> &str {
        let mut at = self;
        while let Some(next) = at.next.get() {
            at = next;
        }
        &at.value
    }

    fn push(&self, value: String) {
        let mut at = self;
        while let Some(next) = at.next.get() {
            at = next;
        }
        if at.value != value {
            let _ = at.next.set(Box::new(Self::new(value)));
        }
    }
}

type Stamp = [Option<(SystemTime, u64)>; 2];

fn stamp(data_dir: &Path) -> Stamp {
    let (cert, key) = tailscale::cert_files(data_dir);
    [cert, key].map(|path| {
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    })
}

/// A certificate chain and its key, read from the files.
struct Pair {
    key: Arc<CertifiedKey>,
    leaf: Vec<u8>,
}

fn read_pem(path: &Path) -> Result<String, String> {
    read_capped(path, MAX_FILE_BYTES)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| format!("could not read {}", path.display()))
}

/// Every certificate of a PEM file, the leaf first: a phone needs the intermediate too.
fn chain(pem: &str) -> Result<Vec<Vec<u8>>, String> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    let mut rest = pem;
    let mut chain = Vec::new();
    while let Some(at) = rest.find(BEGIN) {
        chain.push(pem_to_der(&rest[at..], "CERTIFICATE")?);
        rest = &rest[at + BEGIN.len()..];
    }
    if chain.is_empty() {
        return Err("missing CERTIFICATE PEM header".to_owned());
    }
    Ok(chain)
}

fn load_pair(data_dir: &Path) -> Result<Pair, String> {
    let (cert_path, key_path) = tailscale::cert_files(data_dir);
    let chain = chain(&read_pem(&cert_path)?)?;
    let key = private_key_der(&read_pem(&key_path)?)?;
    let leaf = chain.first().cloned().unwrap_or_default();
    let chain = chain.into_iter().map(CertificateDer::from).collect();
    // Refuses a key that is not the certificate's: one file of the two was replaced.
    let key = CertifiedKey::from_der(chain, key, &server_provider())
        .map_err(|err| format!("tls certificate: {err}"))?;
    Ok(Pair {
        key: Arc::new(key),
        leaf,
    })
}

/// The pair being served, read again whenever its files change (a renewal here, by the app or
/// by hand), with no restart of the listener.
#[derive(Debug)]
pub(crate) struct CertFiles {
    data_dir: PathBuf,
    served: Mutex<(Stamp, Arc<CertifiedKey>)>,
    fingerprints: Fingerprints,
    not_after: AtomicU64,
    /// Whether the certificate is for a `ts.net` name, so Tailscale issued it.
    tailnet_name: bool,
}

impl CertFiles {
    /// [`Self::load`], fetching again a Tailscale pair that does not load (the computer stopped
    /// between the writes of the certificate and of the key).
    pub(crate) fn load_or_repair(
        data_dir: &Path,
        find: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<Self, String> {
        Self::load(data_dir).or_else(|why| {
            let (cert, _) = tailscale::cert_files(data_dir);
            let ours = read_pem(&cert)
                .and_then(|pem| chain(&pem))
                .is_ok_and(|chain| chain.first().is_some_and(|leaf| issued_for_tailnet(leaf)));
            let Some(bin) = find().filter(|_| ours) else {
                return Err(why);
            };
            check(&bin, data_dir, lumen_core::timeutil::now_secs())?;
            Self::load(data_dir)
        })
    }

    pub(crate) fn load(data_dir: &Path) -> Result<Self, String> {
        let seen = stamp(data_dir);
        let pair = load_pair(data_dir)?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            served: Mutex::new((seen, pair.key)),
            fingerprints: Fingerprints::new(sha256_hex(&pair.leaf)),
            not_after: AtomicU64::new(validity(&pair.leaf).map_or(0, |(_, until)| until)),
            tailnet_name: issued_for_tailnet(&pair.leaf),
        })
    }

    /// The pair to serve now. Files that do not load (half replaced) leave the old one.
    pub(crate) fn current(&self) -> Arc<CertifiedKey> {
        let mut served = lock(&self.served);
        let now = stamp(&self.data_dir);
        if now != served.0 {
            served.0 = now;
            if let Ok(pair) = load_pair(&self.data_dir) {
                served.1 = pair.key;
                self.fingerprints.push(sha256_hex(&pair.leaf));
                if let Some((_, until)) = validity(&pair.leaf) {
                    self.not_after.store(until, Ordering::Relaxed);
                }
            }
        }
        Arc::clone(&served.1)
    }

    pub(crate) fn fingerprint(&self) -> &str {
        self.fingerprints.newest()
    }

    pub(crate) fn not_after(&self) -> u64 {
        self.not_after.load(Ordering::Relaxed)
    }
}

impl ResolvesServerCert for CertFiles {
    fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(self.current())
    }
}

/// One DER element: its tag, its content and what follows it.
fn element(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = bytes.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let mut length = usize::from(first);
    if first >= 0x80 {
        let digits = usize::from(first & 0x7f);
        if digits == 0 || digits > 3 || rest.len() < digits {
            return None;
        }
        let (size, after) = rest.split_at(digits);
        length = size
            .iter()
            .fold(0, |sum, digit| (sum << 8) | usize::from(*digit));
        rest = after;
    }
    if rest.len() < length {
        return None;
    }
    let (content, after) = rest.split_at(length);
    Some((tag, content, after))
}

/// Unix seconds of a `UTCTime` or `GeneralizedTime` in the form certificates use.
fn time(tag: u8, text: &[u8]) -> Option<u64> {
    let digits = std::str::from_utf8(text.strip_suffix(b"Z")?).ok()?;
    let (year, rest) = match (tag, digits.len()) {
        (0x17, 12) => {
            let short: i64 = digits.get(..2)?.parse().ok()?;
            (
                short + if short < 50 { 2000 } else { 1900 },
                digits.get(2..)?,
            )
        }
        (0x18, 14) => (digits.get(..4)?.parse().ok()?, digits.get(4..)?),
        _ => return None,
    };
    let part = |at: usize| rest.get(at..at + 2)?.parse::<i64>().ok();
    let (month, day) = (part(0)?, part(2)?);
    let days = lumen_common::civil::days_from_civil(
        year,
        u32::try_from(month).ok()?,
        u32::try_from(day).ok()?,
    );
    u64::try_from(days * 86_400 + part(4)? * 3600 + part(6)? * 60 + part(8)?).ok()
}

/// `(notBefore, notAfter)` of a certificate, in Unix seconds.
fn validity(certificate: &[u8]) -> Option<(u64, u64)> {
    let (_, certificate, _) = element(certificate)?;
    let (_, mut fields, _) = element(certificate)?;
    let (tag, _, after) = element(fields)?;
    // The version, absent in the oldest form.
    if tag == 0xa0 {
        fields = after;
    }
    // Serial number, signature algorithm, issuer.
    for _ in 0..3 {
        fields = element(fields)?.2;
    }
    let (_, both, _) = element(fields)?;
    let (from_tag, from, after) = element(both)?;
    let (until_tag, until, _) = element(after)?;
    Some((time(from_tag, from)?, time(until_tag, until)?))
}

fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}

fn issued_for_tailnet(leaf: &[u8]) -> bool {
    holds(leaf, b".ts.net")
}

/// Whether the certificate names `name` as a DNS subject alternative name.
fn names(leaf: &[u8], name: &str) -> bool {
    let Ok(length) = u8::try_from(name.len()) else {
        return false;
    };
    let mut entry = vec![0x82];
    if length >= 0x80 {
        entry.push(0x81);
    }
    entry.push(length);
    entry.extend_from_slice(name.as_bytes());
    holds(leaf, &entry)
}

/// Let's Encrypt asks for renewal two thirds into the lifetime, whatever the lifetime is.
fn due(leaf: &[u8], now: u64) -> bool {
    validity(leaf)
        .is_none_or(|(from, until)| now.saturating_add(until.saturating_sub(from) / 3) >= until)
}

/// Fetch the certificate again when a third or less of its lifetime is left, when the pair on
/// disk does not load, or when it does not name this computer any more. `Ok(true)` when the
/// files were replaced.
pub(crate) fn renew(bin: &Path, data_dir: &Path, now: u64) -> Result<bool, String> {
    let current = load_pair(data_dir).ok();
    let overdue = current.as_ref().is_none_or(|pair| due(&pair.leaf, now));
    let status = tailscale::probe_with(bin);
    let Some(name) = status.magic_dns_name().filter(|_| status.running) else {
        // Nothing to report while the certificate in use is good.
        return if overdue {
            Err(status
                .reported_error()
                .map_or_else(|| "Tailscale is not running".to_owned(), str::to_owned))
        } else {
            Ok(false)
        };
    };
    if !overdue && current.as_ref().is_some_and(|pair| names(&pair.leaf, name)) {
        return Ok(false);
    }
    // Ask for one that is not itself about due: `tailscaled` may hand out what it has cached.
    let at_least = current
        .as_ref()
        .and_then(|pair| validity(&pair.leaf))
        .map(|(from, until)| until.saturating_sub(from) / 3);
    tailscale::fetch_cert_valid_for(bin, data_dir, name, at_least)?;
    if due(&load_pair(data_dir)?.leaf, now) {
        return Err("tailscale cert returned a certificate that expires soon".to_owned());
    }
    Ok(true)
}

/// Run [`renew`] and keep what phones are told about it.
pub(crate) fn check(bin: &Path, data_dir: &Path, now: u64) -> Result<bool, String> {
    let result = renew(bin, data_dir, now);
    let marker = tailscale::cert_dir(data_dir).join(FAILED_FILE);
    match &result {
        Ok(_) => {
            let _ = std::fs::remove_file(marker);
        }
        Err(_) => {
            let until = load_pair(data_dir)
                .ok()
                .and_then(|pair| validity(&pair.leaf))
                .map_or(0, |(_, until)| until);
            let _ = write_private_atomic(&marker, until.to_string().as_bytes());
        }
    }
    result
}

/// When the certificate that could not be renewed expires; `None` while all is well.
pub(crate) fn failed_renewal(data_dir: &Path) -> Option<u64> {
    let bytes = read_capped(&tailscale::cert_dir(data_dir).join(FAILED_FILE), 32)?;
    std::str::from_utf8(&bytes).ok()?.parse().ok()
}

/// Keep the certificate of a running server current until the returned sender is dropped.
/// `None` for a certificate Tailscale did not issue: it is its owner's to renew.
pub(crate) fn watch(
    files: &Arc<CertFiles>,
    find: fn() -> Option<PathBuf>,
) -> Option<mpsc::Sender<()>> {
    if !files.tailnet_name {
        return None;
    }
    let files = Arc::clone(files);
    let (stop, stopped) = mpsc::channel();
    std::thread::Builder::new()
        .name("lumen-cert-renewal".to_owned())
        .spawn(move || {
            let mut checked: Option<u64> = None;
            loop {
                let now = lumen_core::timeutil::now_secs();
                // A clock set back counts as due: the wait would otherwise never end.
                if checked.is_none_or(|at| now < at || now - at >= CHECK_SECS) {
                    checked = Some(now);
                    if let Some(bin) = find() {
                        // The failure is kept for the phones by `check`.
                        let _ = check(&bin, &files.data_dir, now);
                        files.current();
                    }
                }
                if stopped.recv_timeout(WAKE) != Err(RecvTimeoutError::Timeout) {
                    break;
                }
            }
        })
        .ok()?;
    Some(stop)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256, date_time_ymd};

    use super::*;
    use crate::test_dir::TestDir;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn certificate_times_read_as_unix_seconds() {
        assert_eq!(time(0x17, b"700101000000Z"), Some(0));
        assert_eq!(time(0x17, b"240229235959Z"), Some(1_709_251_199));
        assert_eq!(time(0x18, b"20261219170000Z"), Some(1_797_699_600));
        // Two-digit years from 50 are in the last century, so this one is before 1970.
        assert_eq!(time(0x17, b"691231235959Z"), None);
        assert_eq!(time(0x17, b"491231235959Z"), Some(2_524_607_999));
        assert_eq!(time(0x18, b"19691231235959Z"), None);
        assert_eq!(time(0x17, b"240101Z"), None);
    }

    /// A self-signed pair for `name`, valid between the two years, as PEM.
    fn pem(name: &str, from: i32, until: i32) -> Result<(String, String), String> {
        let mut params =
            CertificateParams::new(vec![name.to_owned()]).map_err(|err| err.to_string())?;
        params.not_before = date_time_ymd(from, 1, 1);
        params.not_after = date_time_ymd(until, 1, 1);
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(|err| err.to_string())?;
        let cert = params.self_signed(&key).map_err(|err| err.to_string())?;
        Ok((cert.pem(), key.serialize_pem()))
    }

    fn place(dir: &Path, pair: &(String, String)) -> Result<(), String> {
        let (cert, key) = tailscale::cert_files(dir);
        std::fs::create_dir_all(tailscale::cert_dir(dir)).map_err(|err| err.to_string())?;
        std::fs::write(cert, &pair.0).map_err(|err| err.to_string())?;
        std::fs::write(key, &pair.1).map_err(|err| err.to_string())
    }

    /// A `tailscale` that logs its calls, is `name` on the tailnet and hands out `next`.
    fn fake(dir: &Path, name: &str, next: Option<&(String, String)>) -> Result<PathBuf, String> {
        let write = |file: &str, text: &str| {
            std::fs::write(dir.join(file), text).map_err(|err| err.to_string())
        };
        let cert = match next {
            Some((cert, key)) => {
                write("next-cert.pem", cert)?;
                write("next-key.pem", key)?;
                "while [ $# -gt 0 ]; do case \"$1\" in \
                 --cert-file) cp \"$d/next-cert.pem\" \"$2\"; shift ;; \
                 --key-file) cp \"$d/next-key.pem\" \"$2\"; shift ;; \
                 esac; shift; done"
            }
            None => "echo 'acme: rate limited' >&2; exit 1",
        };
        write(
            "tailscale",
            &format!(
                "#!/bin/sh\nd='{}'\necho \"$*\" >> \"$d/calls\"\ncase \"$1\" in\n\
                 status) printf '%s' '{{\"BackendState\":\"Running\",\"Self\":{{\"DNSName\":\"{name}.\"}}}}' ;;\n\
                 cert) {cert} ;;\nesac\n",
                dir.display()
            ),
        )?;
        let bin = dir.join("tailscale");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))
            .map_err(|err| err.to_string())?;
        Ok(bin)
    }

    fn calls(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("calls")).unwrap_or_default()
    }

    #[test]
    fn the_validity_of_a_certificate_is_read_from_it() -> Result<(), String> {
        let (cert, _) = pem("box.tail.ts.net", 2024, 2051)?;
        let leaf = chain(&cert)?.remove(0);
        // 2024-01-01 as UTCTime and 2051-01-01 as GeneralizedTime.
        assert_eq!(validity(&leaf), Some((1_704_067_200, 2_556_144_000)));
        assert!(names(&leaf, "box.tail.ts.net") && !names(&leaf, "tail.ts.net"));
        assert!(issued_for_tailnet(&leaf));
        Ok(())
    }

    #[test]
    fn an_old_tailscale_certificate_is_fetched_again() -> Result<(), String> {
        let dir = TestDir::new("cert-old")?;
        place(&dir, &pem("box.tail.ts.net", 2020, 2021)?)?;
        let fresh = pem("box.tail.ts.net", 2026, 2030)?;
        let bin = fake(&dir, "box.tail.ts.net", Some(&fresh))?;
        assert_eq!(check(&bin, &dir, NOW), Ok(true));
        assert!(
            calls(&dir).contains("cert --min-validity="),
            "{}",
            calls(&dir)
        );
        assert_eq!(failed_renewal(&dir), None);
        // Now far from its end: looked at, not fetched.
        std::fs::remove_file(dir.join("calls")).map_err(|err| err.to_string())?;
        assert_eq!(check(&bin, &dir, NOW), Ok(false));
        assert!(!calls(&dir).contains("cert"), "{}", calls(&dir));
        Ok(())
    }

    #[test]
    fn a_renamed_computer_or_a_half_replaced_pair_is_fetched_again() -> Result<(), String> {
        let dir = TestDir::new("cert-renamed")?;
        place(&dir, &pem("old.tail.ts.net", 2026, 2030)?)?;
        let fresh = pem("box.tail.ts.net", 2026, 2030)?;
        let bin = fake(&dir, "box.tail.ts.net", Some(&fresh))?;
        assert_eq!(check(&bin, &dir, NOW), Ok(true));
        // Killed between the two writes: the key of another certificate.
        let other = pem("box.tail.ts.net", 2026, 2030)?;
        place(&dir, &(fresh.0, other.1))?;
        assert_eq!(check(&bin, &dir, NOW), Ok(true));
        assert!(load_pair(&dir).is_ok());
        Ok(())
    }

    #[test]
    fn a_failed_renewal_reaches_the_phone() -> Result<(), String> {
        let dir = TestDir::new("cert-failed")?;
        place(&dir, &pem("box.tail.ts.net", 2020, 2021)?)?;
        let bin = fake(&dir, "box.tail.ts.net", None)?;
        let failed = check(&bin, &dir, NOW);
        assert!(failed.is_err_and(|err| err.contains("rate limited")));
        assert_eq!(failed_renewal(&dir), Some(1_609_459_200));
        std::fs::write(dir.join(lumen_core::paths::COMPANION_STATE_FILE), "{}")
            .map_err(|err| err.to_string())?;
        let state = super::super::store::state_body(&dir).unwrap_or_default();
        let state: serde_json::Value =
            serde_json::from_slice(&state).map_err(|err| err.to_string())?;
        assert_eq!(
            state["cert_warning"]["expires"], 1_609_459_200_u64,
            "{state}"
        );
        Ok(())
    }

    #[test]
    fn replaced_files_are_served_without_a_restart_with_the_whole_chain() -> Result<(), String> {
        let dir = TestDir::new("cert-reload")?;
        let first = pem("box.tail.ts.net", 2026, 2030)?;
        place(&dir, &first)?;
        let files = CertFiles::load(&dir)?;
        let before = files.fingerprint().to_owned();
        let second = pem("box.tail.ts.net", 2026, 2031)?;
        // Leaf and intermediate, as Tailscale writes them.
        place(&dir, &(format!("{}{}", second.0, first.0), second.1))?;
        assert_eq!(files.current().cert.len(), 2);
        assert_ne!(files.fingerprint(), before);
        // A file that does not load leaves what is being served.
        place(&dir, &("cut".to_owned(), String::new()))?;
        assert_eq!(files.current().cert.len(), 2);
        Ok(())
    }

    #[test]
    fn a_half_replaced_pair_is_repaired_when_the_server_starts() -> Result<(), String> {
        let dir = TestDir::new("cert-repair")?;
        let fresh = pem("box.tail.ts.net", 2026, 2090)?;
        let other = pem("box.tail.ts.net", 2026, 2090)?;
        place(&dir, &(other.0, fresh.1.clone()))?;
        let bin = fake(&dir, "box.tail.ts.net", Some(&fresh))?;
        assert!(CertFiles::load_or_repair(&dir, || Some(bin)).is_ok());
        Ok(())
    }

    #[test]
    fn only_a_certificate_tailscale_issued_is_renewed() -> Result<(), String> {
        let dir = TestDir::new("cert-own")?;
        place(&dir, &pem("box.lumen.test", 2020, 2021)?)?;
        let files = Arc::new(CertFiles::load(&dir)?);
        assert!(watch(&files, || None).is_none());
        Ok(())
    }
}
