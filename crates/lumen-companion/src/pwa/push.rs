//! Web Push to paired phones: VAPID identification (RFC 8292) and `aes128gcm` payload
//! encryption (RFC 8291), so a notification reaches a phone whose page is closed.
//!
//! The browser's push service only ever sees ciphertext. Subscriptions live in
//! `push-subscriptions.json` and are sent to only while their device stays paired.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use lumen_share::util::{base64_decode, base64_encode};
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use ring::{aead, agreement, hkdf};
use serde::{Deserialize, Serialize};

use super::store::fsio::{read_capped, write_private_atomic};
use super::store::{Devices, MAX_STATE_BYTES, lock};

const SUBSCRIPTIONS_FILE: &str = "push-subscriptions.json";
const KEY_FILE: &str = "push-vapid.p8";
/// Serialises making the key across processes.
const KEY_LOCK_FILE: &str = "push-vapid.lock";
const KEY_LOCK_TIMEOUT: Duration = Duration::from_secs(5);
/// Hosts of the browser vendors' push services; nothing else is ever contacted.
const PUSH_HOSTS: &[&str] = &[
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "web.push.apple.com",
    "notify.windows.com",
];
/// Uncompressed P-256 point length.
const POINT_LEN: usize = 65;
const MAX_ENDPOINT_CHARS: usize = 2048;
/// How long a push service keeps an undelivered message.
const TTL_SECS: u64 = 12 * 60 * 60;
/// Lifetime of one VAPID token (the limit is 24 hours).
const TOKEN_SECS: u64 = 12 * 60 * 60;
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

/// Serialises read-modify-write of the subscriptions file.
static STORE: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Subscription {
    pub device: String,
    pub endpoint: String,
    /// The browser's public key and authentication secret, base64url.
    pub p256dh: String,
    pub auth: String,
}

fn url64(bytes: &[u8]) -> String {
    base64_encode(bytes)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

fn url64_decode(text: &str) -> Option<Vec<u8>> {
    let mut standard = text
        .trim_end_matches('=')
        .replace('-', "+")
        .replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    base64_decode(&standard)
}

fn crypto(_: ring::error::Unspecified) -> String {
    "push: cryptography failed".to_owned()
}

/// `https://host` of an endpoint on a known push service.
fn endpoint_origin(endpoint: &str) -> Option<String> {
    if endpoint.len() > MAX_ENDPOINT_CHARS || endpoint.chars().any(|c| c.is_control() || c == ' ') {
        return None;
    }
    let rest = endpoint.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let known = PUSH_HOSTS.iter().any(|known| {
        host == *known
            || host
                .strip_suffix(known)
                .is_some_and(|prefix| prefix.ends_with('.'))
    });
    known.then(|| format!("https://{host}"))
}

fn load(data_dir: &Path) -> Vec<Subscription> {
    read_capped(&data_dir.join(SUBSCRIPTIONS_FILE), MAX_STATE_BYTES)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Change the subscription list under the store lock.
fn update(data_dir: &Path, edit: impl FnOnce(&mut Vec<Subscription>)) -> Result<(), String> {
    let _guard = lock(&STORE);
    let mut list = load(data_dir);
    edit(&mut list);
    let bytes = serde_json::to_vec(&list).map_err(|err| format!("push: {err}"))?;
    write_private_atomic(&data_dir.join(SUBSCRIPTIONS_FILE), &bytes)
}

/// Store the subscription of `device`, replacing its earlier one.
pub(crate) fn subscribe(data_dir: &Path, subscription: Subscription) -> Result<(), String> {
    if endpoint_origin(&subscription.endpoint).is_none() {
        return Err("unsupported push service".to_owned());
    }
    let keys_ok = url64_decode(&subscription.p256dh).is_some_and(|key| key.len() == POINT_LEN)
        && url64_decode(&subscription.auth).is_some_and(|auth| auth.len() == 16);
    if !keys_ok {
        return Err("invalid subscription keys".to_owned());
    }
    update(data_dir, |list| {
        list.retain(|known| {
            known.device != subscription.device && known.endpoint != subscription.endpoint
        });
        list.push(subscription);
    })
}

pub(crate) fn unsubscribe(data_dir: &Path, device: &str) -> Result<(), String> {
    update(data_dir, |list| list.retain(|known| known.device != device))
}

/// The key at `path`; `None` when there is none, or what is there is not a key (a kill or a
/// full disk left part of one).
fn read_key(path: &Path, rng: &SystemRandom) -> Result<Option<EcdsaKeyPair>, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            Ok(EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &bytes, rng).ok())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        // Unreadable is not damaged: replacing it would throw a good key away.
        Err(err) => Err(format!("push key: {err}")),
    }
}

/// The VAPID key pair of this data directory, made on first use and again when damaged.
fn vapid_key(data_dir: &Path, rng: &SystemRandom) -> Result<EcdsaKeyPair, String> {
    let path = data_dir.join(KEY_FILE);
    if let Some(key) = read_key(&path, rng)? {
        return Ok(key);
    }
    let _lock = lumen_common::fslock::lock_file(&data_dir.join(KEY_LOCK_FILE), KEY_LOCK_TIMEOUT)
        .map_err(|err| format!("push key: {err}"))?;
    // Another process may have made it while this one waited.
    if let Some(key) = read_key(&path, rng)? {
        return Ok(key);
    }
    // The push services refuse subscriptions made for a lost key; each page subscribes again
    // when it opens. Dropped first, so a stop in between does all of this again.
    if !load(data_dir).is_empty() {
        update(data_dir, Vec::clear)?;
    }
    let document =
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, rng).map_err(crypto)?;
    // Written beside and renamed over: never half there.
    write_private_atomic(&path, document.as_ref())?;
    read_key(&path, rng)?.ok_or_else(|| "push key: unreadable".to_owned())
}

/// The `applicationServerKey` a browser subscribes with.
pub(crate) fn public_key(data_dir: &Path) -> Result<String, String> {
    let key = vapid_key(data_dir, &SystemRandom::new())?;
    Ok(url64(key.public_key().as_ref()))
}

/// The `Authorization` header for a request to `origin`.
fn authorization(
    key: &EcdsaKeyPair,
    origin: &str,
    now: u64,
    rng: &SystemRandom,
) -> Result<String, String> {
    let header = url64(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = serde_json::json!({
        "aud": origin,
        "exp": now + TOKEN_SECS,
        "sub": env!("CARGO_PKG_REPOSITORY"),
    });
    let signed = format!("{header}.{}", url64(claims.to_string().as_bytes()));
    let signature = key.sign(rng, signed.as_bytes()).map_err(crypto)?;
    Ok(format!(
        "vapid t={signed}.{}, k={}",
        url64(signature.as_ref()),
        url64(key.public_key().as_ref())
    ))
}

/// Output length for HKDF expansion.
struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn derive(salt: &[u8], secret: &[u8], info: &[&[u8]], out: &mut [u8]) -> Result<(), String> {
    hkdf::Salt::new(hkdf::HKDF_SHA256, salt)
        .extract(secret)
        .expand(info, Len(out.len()))
        .and_then(|okm| okm.fill(out))
        .map_err(crypto)
}

/// Encrypt `payload` as one `aes128gcm` record for the subscription's keys (RFC 8291).
fn encrypt(
    subscription: &Subscription,
    payload: &[u8],
    rng: &SystemRandom,
) -> Result<Vec<u8>, String> {
    let receiver = url64_decode(&subscription.p256dh).ok_or("push: bad key")?;
    let auth = url64_decode(&subscription.auth).ok_or("push: bad secret")?;
    let private =
        agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, rng).map_err(crypto)?;
    let sender = private.compute_public_key().map_err(crypto)?;
    let mut ikm = [0_u8; 32];
    agreement::agree_ephemeral(
        private,
        &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &receiver),
        |shared| {
            derive(
                &auth,
                shared,
                &[b"WebPush: info\0", &receiver, sender.as_ref()],
                &mut ikm,
            )
        },
    )
    .map_err(crypto)??;
    let mut salt = [0_u8; 16];
    rng.fill(&mut salt).map_err(crypto)?;
    let mut content_key = [0_u8; 16];
    derive(
        &salt,
        &ikm,
        &[b"Content-Encoding: aes128gcm\0"],
        &mut content_key,
    )?;
    let mut nonce = [0_u8; 12];
    derive(&salt, &ikm, &[b"Content-Encoding: nonce\0"], &mut nonce)?;
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &content_key).map_err(crypto)?,
    );
    // 0x02 marks the last record.
    let mut record = [payload, &[2]].concat();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::empty(),
        &mut record,
    )
    .map_err(crypto)?;
    let mut body = salt.to_vec();
    body.extend_from_slice(&4096_u32.to_be_bytes());
    body.push(POINT_LEN as u8);
    body.extend_from_slice(sender.as_ref());
    body.extend_from_slice(&record);
    Ok(body)
}

/// POST one encrypted message and return the push service's status.
fn send_one(
    agent: &ureq::Agent,
    subscription: &Subscription,
    authorization: &str,
    body: &[u8],
) -> Result<u16, String> {
    agent
        .post(&subscription.endpoint)
        .header("Authorization", authorization)
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("TTL", TTL_SECS.to_string())
        .header("Urgency", "high")
        .send(body)
        .map(|response| response.status().as_u16())
        .map_err(|err| format!("push: {err}"))
}

fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        lumen_common::net_proxy::apply(ureq::Agent::config_builder())
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(SEND_TIMEOUT))
            .build(),
    )
}

/// The page a tapped notification opens: the session it is about, or the session list.
fn open_url(session: Option<&str>) -> String {
    let Some(session) = session.filter(|id| !id.is_empty()) else {
        return "/".to_owned();
    };
    let mut url = "/?session=".to_owned();
    for byte in session.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// Send `title` and `body` to every paired device that subscribed, opening `session` when
/// tapped; returns how many push services accepted it. Blocks on the network, so call it from
/// a worker thread.
pub fn push_notify(
    data_dir: &Path,
    title: &str,
    body: &str,
    session: Option<&str>,
) -> Result<usize, String> {
    let mut targets = load(data_dir);
    if targets.is_empty() {
        return Ok(0);
    }
    // An expired sign-in gets no more notices.
    let paired = Devices::load(data_dir).live(lumen_core::timeutil::now_secs());
    targets.retain(|target| paired.iter().any(|device| device.id == target.device));
    let rng = SystemRandom::new();
    let key = vapid_key(data_dir, &rng)?;
    let clip = |text: &str, max: usize| text.chars().take(max).collect::<String>();
    let payload = serde_json::json!({
        "title": clip(title, 120),
        "body": clip(body, 300),
        "url": open_url(session),
    })
    .to_string();
    let now = lumen_core::timeutil::now_secs();
    let agent = agent();
    let mut accepted = 0;
    let mut gone = Vec::new();
    let mut failure = None;
    for target in targets {
        let Some(origin) = endpoint_origin(&target.endpoint) else {
            continue;
        };
        let sent = authorization(&key, &origin, now, &rng).and_then(|header| {
            let sealed = encrypt(&target, payload.as_bytes(), &rng)?;
            send_one(&agent, &target, &header, &sealed)
        });
        match sent {
            Ok(200..=299) => accepted += 1,
            // The browser dropped the subscription.
            Ok(404 | 410) => gone.push(target.endpoint),
            Ok(status) => failure = Some(format!("push: service answered {status}")),
            Err(err) => failure = Some(err),
        }
    }
    if !gone.is_empty() {
        update(data_dir, |list| {
            list.retain(|known| !gone.contains(&known.endpoint));
        })?;
    }
    match failure {
        Some(err) if accepted == 0 => Err(err),
        _ => Ok(accepted),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};

    use super::*;
    use crate::test_dir::TestDir;

    struct Browser {
        private: agreement::EphemeralPrivateKey,
        public: Vec<u8>,
        auth: [u8; 16],
    }

    fn browser() -> Result<Browser, String> {
        let rng = SystemRandom::new();
        let private = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
            .map_err(crypto)?;
        let public = private
            .compute_public_key()
            .map_err(crypto)?
            .as_ref()
            .to_vec();
        let mut auth = [0_u8; 16];
        rng.fill(&mut auth).map_err(crypto)?;
        Ok(Browser {
            private,
            public,
            auth,
        })
    }

    fn subscription(browser: &Browser, endpoint: &str) -> Subscription {
        Subscription {
            device: "d1".into(),
            endpoint: endpoint.into(),
            p256dh: url64(&browser.public),
            auth: url64(&browser.auth),
        }
    }

    /// What the browser does with a received body.
    fn decrypt(browser: Browser, body: &[u8]) -> Result<Vec<u8>, String> {
        let (salt, rest) = body.split_at(16);
        let sender = &rest[5..5 + POINT_LEN];
        let mut record = rest[5 + POINT_LEN..].to_vec();
        let mut ikm = [0_u8; 32];
        let receiver = browser.public.clone();
        agreement::agree_ephemeral(
            browser.private,
            &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, sender),
            |shared| {
                derive(
                    &browser.auth,
                    shared,
                    &[b"WebPush: info\0", &receiver, sender],
                    &mut ikm,
                )
            },
        )
        .map_err(crypto)??;
        let mut content_key = [0_u8; 16];
        derive(
            salt,
            &ikm,
            &[b"Content-Encoding: aes128gcm\0"],
            &mut content_key,
        )?;
        let mut nonce = [0_u8; 12];
        derive(salt, &ikm, &[b"Content-Encoding: nonce\0"], &mut nonce)?;
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_128_GCM, &content_key).map_err(crypto)?,
        );
        let plain = key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::empty(),
                &mut record,
            )
            .map_err(crypto)?;
        Ok(plain.strip_suffix(&[2]).ok_or("delimiter")?.to_vec())
    }

    #[test]
    fn a_push_service_receives_a_body_only_the_browser_can_read() -> Result<(), String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let endpoint = format!(
            "http://{}/send/abc",
            listener.local_addr().map_err(|e| e.to_string())?
        );
        let server = std::thread::spawn(move || -> std::io::Result<(String, Vec<u8>)> {
            let (mut stream, _) = listener.accept()?;
            let mut seen = Vec::new();
            let mut chunk = [0_u8; 1024];
            loop {
                let read = stream.read(&mut chunk)?;
                seen.extend_from_slice(&chunk[..read]);
                let Some(end) = seen.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8_lossy(&seen[..end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if seen.len() >= end + 4 + length || read == 0 {
                    stream.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n")?;
                    return Ok((head, seen[end + 4..].to_vec()));
                }
            }
        });
        let dir = TestDir::new("push-send")?;
        let rng = SystemRandom::new();
        let browser = browser()?;
        let target = subscription(&browser, &endpoint);
        let header = authorization(&vapid_key(&dir, &rng)?, "https://push.test", 10, &rng)?;
        let sealed = encrypt(&target, b"approval needed", &rng)?;
        let direct = ureq::Agent::new_with_config(
            lumen_common::net_proxy::direct(ureq::Agent::config_builder()).build(),
        );
        assert_eq!(send_one(&direct, &target, &header, &sealed)?, 201);
        let (head, body) = server
            .join()
            .map_err(|_panic| "server thread")?
            .map_err(|e| e.to_string())?;
        assert!(head.contains("content-encoding: aes128gcm"), "{head}");
        assert!(head.contains("authorization: vapid t="), "{head}");
        assert_eq!(decrypt(browser, &body)?, b"approval needed");
        Ok(())
    }

    #[test]
    fn only_known_push_services_are_accepted() -> Result<(), String> {
        let dir = TestDir::new("push-subscribe")?;
        let browser = browser()?;
        for bad in [
            "http://fcm.googleapis.com/x",
            "https://127.0.0.1/x",
            "https://evilfcm.googleapis.com.example/x",
            "https://evilweb.push.apple.com.attacker/x",
        ] {
            assert!(
                subscribe(&dir, subscription(&browser, bad)).is_err(),
                "{bad}"
            );
        }
        subscribe(
            &dir,
            subscription(
                &browser,
                "https://updates.push.services.mozilla.com/wpush/v2/x",
            ),
        )?;
        assert_eq!(load(&dir).len(), 1);
        // Not a paired device: nothing is sent.
        assert_eq!(push_notify(&dir, "t", "b", None)?, 0);
        unsubscribe(&dir, "d1")?;
        assert!(load(&dir).is_empty());
        Ok(())
    }

    #[test]
    fn a_half_written_push_key_is_replaced_and_its_subscriptions_dropped() -> Result<(), String> {
        let whole =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .map_err(crypto)?;
        for damaged in [&[][..], &whole.as_ref()[..40]] {
            let dir = TestDir::new("push-damaged-key")?;
            subscribe(
                &dir,
                subscription(&browser()?, "https://fcm.googleapis.com/fcm/send/x"),
            )?;
            std::fs::write(dir.join(KEY_FILE), damaged).map_err(|err| err.to_string())?;
            let key = public_key(&dir)?;
            // Made for the old key: the push service would refuse them; the page subscribes again.
            assert!(load(&dir).is_empty());
            assert_eq!(public_key(&dir)?, key, "the new key stays");
        }
        Ok(())
    }

    #[test]
    fn a_notification_opens_the_session_it_is_about() {
        assert_eq!(open_url(None), "/");
        assert_eq!(open_url(Some("")), "/");
        assert_eq!(open_url(Some("s1-a_b.c~")), "/?session=s1-a_b.c~");
        assert_eq!(
            open_url(Some("a b&c=d/é")),
            "/?session=a%20b%26c%3Dd%2F%C3%A9"
        );
    }
}
