//! Plugin catalogs: a JSON index (at an https URL or a local file) that lists plugins people can
//! install with one button, and the rules that make an install from it safe.
//!
//! Index format (`catalogVersion` 1):
//!
//! ```json
//! { "catalogVersion": 1, "id": "acme", "name": "Acme plugins", "generated": 1735000000,
//!   "plugins": [ { "id": "hello", "name": "Hello", "version": "1.2.0", "description": "...",
//!                  "author": "Acme", "homepage": "https://acme.dev/hello", "execution": "command",
//!                  "capabilities": ["net:fetch"], "tags": ["demo"],
//!                  "source": { "kind": "archive", "url": "https://acme.dev/hello-1.2.0.zip", "sha256": "<hex>" } } ],
//!   "signature": { "alg": "ed25519", "keyId": "<hex>", "sig": "<hex>" } }
//! ```
//!
//! * Every archive entry pins the SHA-256 of the file; a download that differs is dropped. A git
//!   entry pins the commit. The manifest inside must carry the entry's id and version.
//! * The index can be signed: the signature is Ed25519 over the SHA-256 of the canonical JSON
//!   (keys sorted, no `signature` member). A catalog added with a public key must verify with it;
//!   a catalog added without a key is shown as unsigned. Nothing is installed without the user
//!   pressing Install, and installing never grants consent.

use super::host::{NetClient, NetRequest};
use super::install::{GitRunner, InstallOptions, Installed, Source, install_with};
use super::semver::Version;
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use lumen_common::hash::hex_encode;
use lumen_common::web_policy;
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

type Res<T> = Result<T, String>;

pub const FORMAT: u64 = 1;
pub const MAX_INDEX_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_ARCHIVE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 500;
const MAX_SOURCES: usize = 16;
const SOURCES_FILE: &str = "plugin-catalogs.json";
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// A catalog the user added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogSource {
    /// Name the user gave it (shown in the gallery).
    pub name: String,
    /// `https://` URL or an absolute path of a local index file.
    pub location: String,
    /// Hex Ed25519 public key the index must be signed with; `None` accepts an unsigned index.
    pub key: Option<String>,
}

/// How far an index can be trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trust {
    /// The signature verified with the key the user pinned; the key id (first 8 bytes, hex).
    Signed(String),
    /// No key was pinned: the index is whatever the location returned.
    Unsigned,
    /// The plugins shipped inside this build.
    Bundled,
}

impl Trust {
    pub fn label(&self) -> String {
        match self {
            Self::Signed(id) => format!("signed {id}"),
            Self::Unsigned => "unsigned".to_owned(),
            Self::Bundled => "bundled".to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntrySource {
    /// Files shipped inside this build, as (relative path, content).
    Bundled {
        files: &'static [(&'static str, &'static str)],
    },
    Archive {
        url: String,
        sha256: String,
    },
    Git {
        url: String,
        reference: Option<String>,
        commit: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub homepage: String,
    pub execution: String,
    pub capabilities: Vec<String>,
    pub tags: Vec<String>,
    pub source: EntrySource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub id: String,
    pub name: String,
    pub generated: u64,
    pub trust: Trust,
    pub entries: Vec<CatalogEntry>,
}

impl Catalog {
    /// Entries whose id, name, description, author or tags contain every word of `query`.
    pub fn search(&self, query: &str) -> Vec<&CatalogEntry> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.entries
            .iter()
            .filter(|entry| {
                let hay = format!(
                    "{} {} {} {} {}",
                    entry.id,
                    entry.name,
                    entry.description,
                    entry.author,
                    entry.tags.join(" ")
                )
                .to_lowercase();
                words.iter().all(|word| hay.contains(word))
            })
            .collect()
    }

    /// The label recorded in the lock file and shown as provenance.
    pub fn provenance_label(&self) -> String {
        format!("{} ({})", self.name, self.trust.label())
    }
}

// ---- sources the user added ----

pub fn load_sources(data_dir: &Path) -> Vec<CatalogSource> {
    let Ok(text) = fs::read_to_string(data_dir.join(SOURCES_FILE)) else {
        return Vec::new();
    };
    let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            Some(CatalogSource {
                name: row.get("name")?.as_str()?.to_owned(),
                location: row.get("location")?.as_str()?.to_owned(),
                key: row.get("key").and_then(Value::as_str).map(str::to_owned),
            })
        })
        .take(MAX_SOURCES)
        .collect()
}

fn save_sources(data_dir: &Path, sources: &[CatalogSource]) -> Res<()> {
    let rows: Vec<Value> = sources
        .iter()
        .map(|s| json!({"name": s.name, "location": s.location, "key": s.key}))
        .collect();
    fs::create_dir_all(data_dir).map_err(|err| format!("create the data folder: {err}"))?;
    lumen_core::fsutil::write_atomic(
        &data_dir.join(SOURCES_FILE),
        serde_json::to_string_pretty(&rows).map_err(|err| err.to_string())?,
    )
    .map_err(|err| format!("write the catalog list: {err}"))
}

/// Check a source the user typed.
pub fn validate_source(source: &CatalogSource) -> Res<()> {
    let name_ok = !source.name.trim().is_empty()
        && source.name.chars().count() <= 64
        && !source.name.chars().any(char::is_control);
    if !name_ok {
        return Err("a catalog name is 1 to 64 plain characters".into());
    }
    if source.location.starts_with("https://") {
        web_policy::split_url(&source.location)?;
    } else if !Path::new(&source.location).is_absolute() {
        return Err("a catalog is an https:// address or an absolute file path".into());
    }
    if let Some(key) = &source.key {
        parse_key(key)?;
    }
    Ok(())
}

pub fn add_source(data_dir: &Path, source: CatalogSource) -> Res<()> {
    validate_source(&source)?;
    let mut sources = load_sources(data_dir);
    if sources
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case(&source.name))
    {
        return Err(format!(
            "a catalog named \"{}\" already exists",
            source.name
        ));
    }
    if sources.len() >= MAX_SOURCES {
        return Err(format!("at most {MAX_SOURCES} catalogs"));
    }
    sources.push(source);
    save_sources(data_dir, &sources)
}

pub fn remove_source(data_dir: &Path, name: &str) -> Res<()> {
    let mut sources = load_sources(data_dir);
    let before = sources.len();
    sources.retain(|s| !s.name.eq_ignore_ascii_case(name));
    if sources.len() == before {
        return Err(format!("no catalog named \"{name}\""));
    }
    save_sources(data_dir, &sources)
}

// ---- parsing and signatures ----

fn parse_key(text: &str) -> Res<VerifyingKey> {
    let bytes = decode_hex(text.trim())
        .ok_or("a catalog key is 64 hex characters (an Ed25519 public key)")?;
    let array: [u8; 32] = bytes.try_into().map_err(|_wrong_length| {
        "a catalog key is 64 hex characters (an Ed25519 public key)".to_owned()
    })?;
    VerifyingKey::from_bytes(&array).map_err(|err| format!("not a valid public key: {err}"))
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// The first 8 bytes of SHA-256 over the public key, hex.
pub fn key_id(key: &VerifyingKey) -> String {
    hex_encode(&Sha256::digest(key.as_bytes())[..8])
}

/// Canonical bytes of an index without its signature: member names sorted, no whitespace.
fn canonical_digest(value: &Value) -> Res<[u8; 32]> {
    let mut body = value.clone();
    if let Some(object) = body.as_object_mut() {
        object.remove("signature");
    }
    let bytes = serde_json::to_vec(&body).map_err(|err| err.to_string())?;
    Ok(Sha256::digest(bytes).into())
}

/// Add a signature member to an index document.
pub fn sign_index(document: &Value, seed: [u8; 32]) -> Res<Value> {
    let key = SigningKey::from_bytes(&seed);
    let digest = canonical_digest(document)?;
    let signature = key.sign(&digest);
    let mut out = document.clone();
    let object = out.as_object_mut().ok_or("an index is a JSON object")?;
    object.insert(
        "signature".into(),
        json!({
            "alg": "ed25519",
            "keyId": key_id(&key.verifying_key()),
            "sig": hex_encode(&signature.to_bytes()),
        }),
    );
    Ok(out)
}

/// The hex public key of a signing seed (what a user pins).
pub fn public_key_hex(seed: [u8; 32]) -> String {
    hex_encode(SigningKey::from_bytes(&seed).verifying_key().as_bytes())
}

/// Parse and verify an index. With `key` the signature is required and must verify.
pub fn parse_index(bytes: &[u8], key: Option<&str>) -> Res<Catalog> {
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err("the catalog is larger than 2 MiB".into());
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|err| format!("the catalog is not valid JSON: {err}"))?;
    let object = value
        .as_object()
        .ok_or("the catalog is not a JSON object")?;
    if object.get("catalogVersion").and_then(Value::as_u64) != Some(FORMAT) {
        return Err(format!(
            "unsupported catalogVersion (this build reads {FORMAT})"
        ));
    }
    let trust = match key {
        Some(text) => {
            let key = parse_key(text)?;
            let signature = object
                .get("signature")
                .and_then(Value::as_object)
                .ok_or("this catalog must be signed, but it carries no signature")?;
            if signature.get("alg").and_then(Value::as_str) != Some("ed25519") {
                return Err("the catalog signature is not ed25519".into());
            }
            let raw = signature
                .get("sig")
                .and_then(Value::as_str)
                .and_then(decode_hex)
                .and_then(|b| <[u8; 64]>::try_from(b).ok())
                .ok_or("the catalog signature is not 128 hex characters")?;
            let digest = canonical_digest(&value)?;
            key.verify_strict(&digest, &Signature::from_bytes(&raw))
                .map_err(|_mismatch| {
                    "the catalog signature does not match its content and the pinned key".to_owned()
                })?;
            Trust::Signed(key_id(&key))
        }
        None => Trust::Unsigned,
    };
    let text = |obj: &Map<String, Value>, name: &str, max: usize| -> Res<String> {
        match obj.get(name) {
            None | Some(Value::Null) => Ok(String::new()),
            Some(Value::String(s)) if s.chars().count() <= max && !s.contains('\0') => {
                Ok(s.clone())
            }
            Some(_) => Err(format!("{name}: text of at most {max} characters")),
        }
    };
    let rows = object
        .get("plugins")
        .and_then(Value::as_array)
        .ok_or("the catalog has no plugins list")?;
    if rows.len() > MAX_ENTRIES {
        return Err(format!("a catalog lists at most {MAX_ENTRIES} plugins"));
    }
    let mut entries: Vec<CatalogEntry> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let at = format!("plugins[{index}]");
        let obj = row.as_object().ok_or_else(|| format!("{at}: an object"))?;
        let id = text(obj, "id", 64)?;
        let valid_id = !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            && !id.starts_with('.');
        if !valid_id {
            return Err(format!("{at}.id: letters, digits, '-', '_' and '.' only"));
        }
        if entries.iter().any(|e| e.id == id) {
            return Err(format!("{at}.id: \"{id}\" is listed twice"));
        }
        let version = text(obj, "version", 32)?;
        if Version::parse(&version).is_none() {
            return Err(format!("{at}.version: not a version number"));
        }
        let src = obj
            .get("source")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("{at}.source: required"))?;
        let url = text(src, "url", 2048)?;
        let source = match src.get("kind").and_then(Value::as_str) {
            Some("archive") => {
                if !url.starts_with("https://") {
                    return Err(format!("{at}.source.url: https:// only"));
                }
                let sha256 = text(src, "sha256", 64)?.to_ascii_lowercase();
                if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(format!("{at}.source.sha256: 64 hex characters, required"));
                }
                EntrySource::Archive { url, sha256 }
            }
            Some("git") => {
                super::install::validate_git_url(&url)
                    .map_err(|err| format!("{at}.source.url: {err}"))?;
                let commit = text(src, "commit", 64)?.to_ascii_lowercase();
                if commit.len() < 12 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(format!(
                        "{at}.source.commit: at least 12 hex characters, required"
                    ));
                }
                let reference = Some(text(src, "ref", 128)?).filter(|r| !r.is_empty());
                EntrySource::Git {
                    url,
                    reference,
                    commit,
                }
            }
            _ => return Err(format!("{at}.source.kind: \"archive\" or \"git\"")),
        };
        let list = |name: &str| -> Vec<String> {
            obj.get(name)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|s| s.chars().count() <= 64)
                        .take(32)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let name = text(obj, "name", 64)?;
        entries.push(CatalogEntry {
            name: if name.is_empty() { id.clone() } else { name },
            id,
            version,
            description: text(obj, "description", 400)?,
            author: text(obj, "author", 64)?,
            homepage: text(obj, "homepage", 512)?,
            execution: text(obj, "execution", 16)?,
            capabilities: list("capabilities"),
            tags: list("tags"),
            source,
        });
    }
    Ok(Catalog {
        id: text(object, "id", 64)?,
        name: {
            let name = text(object, "name", 64)?;
            if name.is_empty() {
                "Catalog".to_owned()
            } else {
                name
            }
        },
        generated: object.get("generated").and_then(Value::as_u64).unwrap_or(0),
        trust,
        entries,
    })
}

// ---- fetching ----

/// GET `url` through `net`, vetting every hop against the shared web policy (https only, never
/// private or local addresses) and reading at most `max` bytes.
pub fn fetch(net: &dyn NetClient, url: &str, max: u64) -> Res<Vec<u8>> {
    let mut url = url.to_owned();
    for _ in 0..=web_policy::MAX_REDIRECTS {
        let (scheme, host, _, _) = web_policy::split_url(&url)?;
        if scheme != "https" {
            return Err("only https:// addresses are fetched".into());
        }
        let validated = web_policy::validate_url_with(&url, &|host, port| net.resolve(host, port))
            .map_err(|err| format!("{host}: {err}"))?;
        let request = NetRequest {
            url: validated.normalized.clone(),
            host: validated.host.clone(),
            addrs: validated.addrs.clone(),
            method: "GET".into(),
            headers: vec![(
                "Accept".into(),
                "application/json, application/zip, */*".into(),
            )],
            body: None,
            timeout: FETCH_TIMEOUT,
            max_bytes: max + 1,
        };
        let response = net.fetch_once(&request)?;
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.clone())
                .ok_or("a redirect without a location")?;
            url = web_policy::resolve_redirect(&url, &location)?;
            continue;
        }
        if response.status != 200 {
            return Err(format!("{host} answered {}", response.status));
        }
        if response.truncated || response.body.len() as u64 > max {
            return Err(format!(
                "the download is larger than {} MiB",
                max / (1024 * 1024)
            ));
        }
        return Ok(response.body);
    }
    Err("too many redirects".into())
}

/// Read, verify and parse the catalog `source` names.
pub fn load_catalog(net: &dyn NetClient, source: &CatalogSource) -> Res<Catalog> {
    let bytes = if source.location.starts_with("https://") {
        fetch(net, &source.location, MAX_INDEX_BYTES)?
    } else {
        let mut bytes = Vec::new();
        fs::File::open(&source.location)
            .map_err(|err| format!("cannot read {}: {err}", source.location))?
            .take(MAX_INDEX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|err| err.to_string())?;
        bytes
    };
    parse_index(&bytes, source.key.as_deref())
}

/// SHA-256 of `bytes`, lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

// ---- installing an entry ----

fn temp_archive(data_dir: &Path) -> Res<PathBuf> {
    let dir = data_dir.join("plugins");
    fs::create_dir_all(&dir).map_err(|err| format!("cannot create the plugins folder: {err}"))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    Ok(dir.join(format!(".download-{}-{nanos}.zip", std::process::id())))
}

/// Name of the catalog of plugins shipped with Lumen.
pub const BUNDLED_NAME: &str = "Lumen";

macro_rules! bundled_file {
    ($plugin:literal, $file:literal) => {
        (
            $file,
            include_str!(concat!("../../../assets/plugins/", $plugin, "/", $file)),
        )
    };
}

const BUNDLED: [&[(&str, &str)]; 2] = [
    &[bundled_file!("git-shortcuts", "lumen-plugin.json")],
    &[
        bundled_file!("review-skills", "lumen-plugin.json"),
        bundled_file!("review-skills", "review.md"),
        bundled_file!("review-skills", "commit.md"),
    ],
];

/// The catalog a gallery starts with: what ships inside this build, installable offline. It
/// stands in until the user adds a catalog of their own.
#[must_use]
pub fn bundled() -> Catalog {
    let entries = BUNDLED
        .iter()
        .filter_map(|files| {
            let (_, manifest) = files.first()?;
            let value: Value = serde_json::from_str(manifest).ok()?;
            let text = |pointer: &str| {
                value
                    .pointer(pointer)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            Some(CatalogEntry {
                id: text("/id"),
                name: text("/name"),
                version: text("/version"),
                description: text("/description"),
                author: text("/author/name"),
                homepage: text("/homepage"),
                execution: text("/execution"),
                capabilities: Vec::new(),
                tags: Vec::new(),
                source: EntrySource::Bundled { files },
            })
        })
        .collect();
    Catalog {
        id: "lumen-bundled".to_owned(),
        name: BUNDLED_NAME.to_owned(),
        generated: 0,
        trust: Trust::Bundled,
        entries,
    }
}

/// The catalog source the bundled plugins are listed under.
#[must_use]
pub fn bundled_source() -> CatalogSource {
    CatalogSource {
        name: BUNDLED_NAME.to_owned(),
        location: String::new(),
        key: None,
    }
}

fn write_bundled(folder: &Path, files: &[(&str, &str)]) -> Res<()> {
    fs::create_dir_all(folder).map_err(|err| format!("cannot create the plugin folder: {err}"))?;
    for (name, content) in files {
        fs::write(folder.join(name), content)
            .map_err(|err| format!("cannot write the plugin: {err}"))?;
    }
    Ok(())
}

/// Download (and verify) or clone the entry, then install it. The plugin still needs consent.
pub fn install_entry(
    data_dir: &Path,
    net: &dyn NetClient,
    git: &dyn GitRunner,
    lumen: &Version,
    catalog: &Catalog,
    entry_id: &str,
) -> Res<Installed> {
    let entry = catalog
        .entries
        .iter()
        .find(|entry| entry.id == entry_id)
        .ok_or_else(|| format!("the catalog does not list \"{entry_id}\""))?;
    let options = InstallOptions {
        expect_id: Some(entry.id.clone()),
        expect_version: Some(entry.version.clone()),
        catalog: Some(catalog.provenance_label()),
    };
    match &entry.source {
        EntrySource::Bundled { files } => {
            // Beside the plugins folder, which only holds installed plugins.
            let name = temp_archive(data_dir)?.with_extension("bundled");
            let folder = data_dir.join(name.file_name().unwrap_or_default());
            let result = write_bundled(&folder, files).and_then(|()| {
                let source = Source::Path(folder.clone());
                install_with(data_dir, &source, git, lumen, &options)
            });
            let _ = fs::remove_dir_all(&folder);
            result
        }
        EntrySource::Archive { url, sha256 } => {
            let bytes = fetch(net, url, MAX_ARCHIVE_BYTES)?;
            let actual = sha256_hex(&bytes);
            if actual != *sha256 {
                return Err(format!(
                    "the download does not match the catalog's SHA-256 (expected {}, got {})",
                    &sha256[..12],
                    &actual[..12]
                ));
            }
            let path = temp_archive(data_dir)?;
            fs::write(&path, &bytes).map_err(|err| format!("cannot save the download: {err}"))?;
            let result = install_with(
                data_dir,
                &Source::Archive(path.clone()),
                git,
                lumen,
                &options,
            );
            let _ = fs::remove_file(&path);
            result
        }
        EntrySource::Git {
            url,
            reference,
            commit,
        } => install_with(
            data_dir,
            &Source::Git {
                url: url.clone(),
                reference: reference.clone(),
                commit: Some(commit.clone()),
            },
            git,
            lumen,
            &options,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({
            "catalogVersion": 1, "id": "acme", "name": "Acme plugins", "generated": 5,
            "plugins": [{
                "id": "hello", "name": "Hello", "version": "1.2.0", "description": "Says hi to the build",
                "author": "Acme", "execution": "command", "capabilities": ["net:fetch"], "tags": ["demo"],
                "source": {"kind": "archive", "url": "https://acme.dev/h.zip", "sha256": "a".repeat(64)}
            }, {
                "id": "notes", "version": "0.1.0",
                "source": {"kind": "git", "url": "https://git.acme.dev/notes", "commit": "0123456789abcdef"}
            }]
        })
    }

    #[test]
    fn unsigned_index_parses_and_searches() {
        let Ok(catalog) = parse_index(doc().to_string().as_bytes(), None) else {
            panic!("parse")
        };
        assert_eq!(catalog.trust, Trust::Unsigned);
        assert_eq!(catalog.entries.len(), 2);
        assert_eq!(catalog.entries[1].name, "notes");
        assert_eq!(catalog.search("build hi").len(), 1);
        assert_eq!(catalog.search("DEMO")[0].id, "hello");
        assert_eq!(catalog.search("").len(), 2);
        assert!(catalog.search("zzz").is_empty());
    }

    #[test]
    fn signature_must_match_the_pinned_key() {
        let seed = [7u8; 32];
        let Ok(signed) = sign_index(&doc(), seed) else {
            panic!("sign")
        };
        let key = public_key_hex(seed);
        let bytes = signed.to_string();
        let Ok(catalog) = parse_index(bytes.as_bytes(), Some(&key)) else {
            panic!("verify")
        };
        assert!(matches!(catalog.trust, Trust::Signed(_)));
        // Another key, no signature, and a tampered body are all refused.
        assert!(parse_index(bytes.as_bytes(), Some(&public_key_hex([8u8; 32]))).is_err());
        assert!(parse_index(doc().to_string().as_bytes(), Some(&key)).is_err());
        let tampered = bytes.replace("Says hi", "Wipes disk");
        assert!(parse_index(tampered.as_bytes(), Some(&key)).is_err());
        // Without a pinned key a signed index still reads, as unsigned.
        assert_eq!(
            parse_index(bytes.as_bytes(), None).map(|c| c.trust),
            Ok(Trust::Unsigned)
        );
    }

    #[test]
    fn hostile_entries_are_refused() {
        type Change = fn(&mut Value);
        let cases: [(&str, Change); 8] = [
            ("a plain http archive", |v: &mut Value| {
                v["plugins"][0]["source"]["url"] = json!("http://acme.dev/h.zip")
            }),
            ("no sha256", |v: &mut Value| {
                v["plugins"][0]["source"]
                    .as_object_mut()
                    .map(|o| o.remove("sha256"));
            }),
            ("short commit", |v: &mut Value| {
                v["plugins"][1]["source"]["commit"] = json!("abc")
            }),
            ("path id", |v: &mut Value| {
                v["plugins"][0]["id"] = json!("../evil")
            }),
            ("duplicate", |v: &mut Value| {
                v["plugins"][1]["id"] = json!("hello")
            }),
            ("bad version", |v: &mut Value| {
                v["plugins"][0]["version"] = json!("latest")
            }),
            ("file git url", |v: &mut Value| {
                v["plugins"][1]["source"]["url"] = json!("file:///etc")
            }),
            ("wrong format", |v: &mut Value| {
                v["catalogVersion"] = json!(2)
            }),
        ];
        for (what, change) in cases {
            let mut value = doc();
            change(&mut value);
            assert!(
                parse_index(value.to_string().as_bytes(), None).is_err(),
                "{what}"
            );
        }
        assert!(parse_index(b"not json", None).is_err());
        assert!(parse_index(&vec![b' '; MAX_INDEX_BYTES as usize + 1], None).is_err());
    }

    #[test]
    fn sources_are_stored_and_validated() {
        let dir = crate::test_dir::TestDir::new("catalog-sources");
        let add = |name: &str, location: &str, key: Option<&str>| {
            add_source(
                &dir,
                CatalogSource {
                    name: name.into(),
                    location: location.into(),
                    key: key.map(str::to_owned),
                },
            )
        };
        assert!(
            add(
                "Acme",
                "https://acme.dev/index.json",
                Some(&public_key_hex([1; 32]))
            )
            .is_ok()
        );
        assert!(
            add("acme", "https://other.dev/i.json", None).is_err(),
            "names are unique"
        );
        assert!(add("Rel", "index.json", None).is_err());
        assert!(add("Key", "https://acme.dev/i.json", Some("zz")).is_err());
        assert!(add("Local", &dir.join("i.json").display().to_string(), None).is_ok());
        assert_eq!(load_sources(&dir).len(), 2);
        assert!(remove_source(&dir, "ACME").is_ok());
        assert!(remove_source(&dir, "ghost").is_err());
        assert_eq!(load_sources(&dir)[0].name, "Local");
    }
}
