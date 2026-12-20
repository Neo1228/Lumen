//! Share destinations behind one trait: local file export, the companion server's expiring link,
//! a GitHub secret gist (REST token or `gh`), and an S3-compatible bucket (SigV4 PUT plus a
//! presigned GET). All network destinations are built from user-supplied configuration; errors
//! never echo credentials.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::bundle::{BundleKind, PackedBundle, validate_name};
use crate::error::ShareError;
use crate::sigv4::{
    Credentials, PresignRequest, SignRequest, format_timestamp, presign_url, sign_request,
};
use crate::store::{DestinationKind, GistConfig, S3Config, ShareSettings, ShareStore, SharedLink};
use crate::util::{base64_encode, random_hex, slug};

const HTTP_TIMEOUT_SECS: u64 = 25;
const RESPONSE_CAP: u64 = 512 * 1024;
const CLI_TIMEOUT_SECS: u64 = 30;

/// What a destination produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub id: String,
    pub url: String,
    pub local_path: Option<String>,
    pub remote_id: String,
    pub token: String,
    pub expires_at: Option<u64>,
    pub destination: DestinationKind,
}

/// A place a bundle can be published to and revoked from.
pub trait ShareDestination {
    /// Publish `bundle`; `now` is Unix seconds.
    fn publish(&self, bundle: &PackedBundle, now: u64) -> Result<Published, ShareError>;
    /// Revoke a previously published link.
    fn revoke(&self, link: &SharedLink, now: u64) -> Result<(), ShareError>;
}

/// Build the configured destination from settings, `now`, and the active companion base URL.
pub fn destination_from_settings(
    data_dir: &Path,
    settings: &ShareSettings,
    companion_base: Option<&str>,
) -> Result<Box<dyn ShareDestination + Send>, ShareError> {
    match settings.destination {
        DestinationKind::FileExport => Ok(Box::new(FileExport::new(
            data_dir.join("exports").join("shares"),
        ))),
        DestinationKind::Companion => {
            let base = if settings.companion_base.trim().is_empty() {
                companion_base
                    .unwrap_or("http://127.0.0.1:7341")
                    .trim()
                    .to_owned()
            } else {
                settings.companion_base.trim().to_owned()
            };
            validate_base_url(&base, true)?;
            Ok(Box::new(CompanionDestination {
                store: ShareStore::new(data_dir),
                base_url: base.trim_end_matches('/').to_owned(),
                ttl_secs: settings.companion_expiry_secs.max(1),
            }))
        }
        DestinationKind::GitHubGist => Ok(Box::new(GistDestination {
            config: settings.gist.clone(),
        })),
        DestinationKind::S3 => {
            let config = settings.s3.clone().ok_or_else(|| {
                ShareError::Config(
                    "S3 destination needs endpoint, bucket, region and credentials in sharing.json"
                        .to_owned(),
                )
            })?;
            Ok(Box::new(S3Destination { config }))
        }
    }
}

/// Export bundles under a local directory (private files).
#[derive(Clone, Debug)]
pub struct FileExport {
    dir: PathBuf,
}

impl FileExport {
    /// Export into `dir`.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Directory bundles are written to.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl ShareDestination for FileExport {
    fn publish(&self, bundle: &PackedBundle, _now: u64) -> Result<Published, ShareError> {
        lumen_core::fsutil::ensure_private_dir(&self.dir)?;
        let base = slug(&bundle.manifest.name);
        let short = &bundle.manifest.signature[..12.min(bundle.manifest.signature.len())];
        let file_name = format!("{base}-{short}.{}", crate::bundle::EXT);
        let path = self.dir.join(&file_name);
        lumen_core::fsutil::write_private(&path, &bundle.bytes)?;
        let shown = path.display().to_string();
        Ok(Published {
            id: random_hex(8),
            url: shown.clone(),
            local_path: Some(shown),
            remote_id: String::new(),
            token: String::new(),
            expires_at: None,
            destination: DestinationKind::FileExport,
        })
    }

    fn revoke(&self, link: &SharedLink, _now: u64) -> Result<(), ShareError> {
        if let Some(path) = &link.local_path
            && Path::new(path).starts_with(&self.dir)
        {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }
}

/// Unlisted, expiring link served by the companion server from `<data dir>/shares/<id>/`.
#[derive(Clone, Debug)]
pub struct CompanionDestination {
    pub store: ShareStore,
    pub base_url: String,
    pub ttl_secs: u64,
}

impl ShareDestination for CompanionDestination {
    fn publish(&self, bundle: &PackedBundle, now: u64) -> Result<Published, ShareError> {
        let id = random_hex(8);
        let token = random_hex(16);
        self.store.write_companion_bundle(&id, bundle)?;
        let url = format!("{}/s/{id}/{token}", self.base_url.trim_end_matches('/'));
        Ok(Published {
            id,
            url,
            local_path: None,
            remote_id: String::new(),
            token,
            expires_at: Some(now.saturating_add(self.ttl_secs)),
            destination: DestinationKind::Companion,
        })
    }

    fn revoke(&self, link: &SharedLink, _now: u64) -> Result<(), ShareError> {
        self.store.revoke(&link.id)?;
        Ok(())
    }
}

/// GitHub secret gist: REST API when a token is configured, otherwise the `gh` CLI.
#[derive(Clone, Debug)]
pub struct GistDestination {
    pub config: GistConfig,
}

impl GistDestination {
    /// Validate and normalise the API base.
    fn api_base(&self) -> Result<String, ShareError> {
        validate_base_url(&self.config.base_url, true)
    }
}

impl ShareDestination for GistDestination {
    fn publish(&self, bundle: &PackedBundle, _now: u64) -> Result<Published, ShareError> {
        let manifest = &bundle.manifest;
        let short = &manifest.signature[..10.min(manifest.signature.len())];
        let file_name = format!(
            "{}-{short}.{}.b64",
            slug(&manifest.name),
            crate::bundle::EXT
        );
        let content = base64_encode(&bundle.bytes);
        let description = if manifest.description.trim().is_empty() {
            format!("Lumen {} bundle: {}", manifest.kind.slug(), manifest.name)
        } else {
            format!(
                "Lumen {} bundle: {} — {}",
                manifest.kind.slug(),
                manifest.name,
                manifest.description
            )
        };
        if let Some(token) = self
            .config
            .token
            .as_deref()
            .filter(|token| !token.trim().is_empty())
        {
            let base = self.api_base()?;
            let url = format!("{base}/gists");
            let payload = json!({
                "description": description,
                "public": false,
                "files": { file_name: { "content": content } }
            });
            let response = http_agent()
                .post(&url)
                .header("Authorization", &format!("Bearer {}", token.trim()))
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .header("User-Agent", "Lumen")
                .header("Content-Type", "application/json")
                .send_json(&payload);
            let (status, body) = finish_http("GitHub gist", response)?;
            if !(200..300).contains(&status) {
                return Err(ShareError::Destination(format!(
                    "GitHub gist returned HTTP {status}: {}",
                    error_detail(&body)
                )));
            }
            let value: Value = serde_json::from_slice(&body)
                .map_err(|err| ShareError::Destination(format!("invalid gist response: {err}")))?;
            let remote_id = value
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let html_url = value
                .get("html_url")
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
                .map(str::to_owned)
                .or_else(|| Some(format!("https://gist.github.com/{remote_id}")))
                .unwrap_or_default();
            return Ok(Published {
                id: random_hex(8),
                url: html_url,
                local_path: None,
                remote_id,
                token: String::new(),
                expires_at: None,
                destination: DestinationKind::GitHubGist,
            });
        }
        self.publish_with_gh(&description, &file_name, &content)
    }

    fn revoke(&self, link: &SharedLink, _now: u64) -> Result<(), ShareError> {
        if link.remote_id.is_empty() {
            return Ok(());
        }
        if self
            .config
            .token
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty())
        {
            let base = self.api_base()?;
            let token = self.config.token.as_deref().unwrap_or_default().trim();
            let url = format!("{base}/gists/{}", link.remote_id);
            let response = http_agent()
                .delete(&url)
                .header("Authorization", &format!("Bearer {token}"))
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", "Lumen")
                .call();
            let (status, body) = finish_http("GitHub gist", response)?;
            if !(200..300).contains(&status) && status != 404 {
                return Err(ShareError::Destination(format!(
                    "GitHub gist delete returned HTTP {status}: {}",
                    error_detail(&body)
                )));
            }
            return Ok(());
        }
        let program = self.config.gh_program.as_deref().unwrap_or("gh");
        let output = run_cli(
            program,
            &[
                "api".to_owned(),
                "--method".to_owned(),
                "DELETE".to_owned(),
                format!("/gists/{}", link.remote_id),
            ],
        )?;
        if !output.status.success() {
            return Err(ShareError::Destination(format!(
                "gh could not delete the gist: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    }
}

impl GistDestination {
    fn publish_with_gh(
        &self,
        description: &str,
        file_name: &str,
        content: &str,
    ) -> Result<Published, ShareError> {
        let dir = std::env::temp_dir().join(format!("lumen-gist-{}", random_hex(6)));
        lumen_core::fsutil::ensure_private_dir(&dir)?;
        let path = dir.join(file_name);
        lumen_core::fsutil::write_private(&path, content)?;
        let program = self.config.gh_program.as_deref().unwrap_or("gh");
        let result = run_cli(
            program,
            &[
                "gist".to_owned(),
                "create".to_owned(),
                "--desc".to_owned(),
                description.to_owned(),
                path.display().to_string(),
            ],
        );
        let _ = fs::remove_dir_all(&dir);
        let output = result?;
        if !output.status.success() {
            return Err(ShareError::Destination(format!(
                "gh gist create failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let url = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .find(|line| line.starts_with("https://"))
            .unwrap_or_default()
            .to_owned();
        if url.is_empty() {
            return Err(ShareError::Destination(
                "gh gist create did not print a URL".to_owned(),
            ));
        }
        let remote_id = url.rsplit('/').next().unwrap_or_default().to_owned();
        Ok(Published {
            id: random_hex(8),
            url,
            local_path: None,
            remote_id,
            token: String::new(),
            expires_at: None,
            destination: DestinationKind::GitHubGist,
        })
    }
}

/// S3-compatible bucket: PUT signed with SigV4, link is a presigned GET (or a public base URL).
#[derive(Clone, Debug)]
pub struct S3Destination {
    pub config: S3Config,
}

impl S3Destination {
    /// Presigned PUT URL for a new object key (recipient can upload without credentials).
    pub fn presign_put(&self, key: &str, now: u64) -> Result<String, ShareError> {
        let endpoint = Endpoint::parse(&self.config.endpoint)?;
        validate_bucket(&self.config.bucket)?;
        let path = endpoint.object_path(&self.config.bucket, key);
        let expires = self
            .config
            .expiry_secs
            .unwrap_or(7 * 86_400)
            .clamp(1, 604_800);
        let timestamp = format_timestamp(now);
        Ok(presign_url(&PresignRequest {
            method: "PUT",
            scheme: endpoint.scheme(),
            host: &endpoint.host_header(),
            path: &path,
            timestamp: &timestamp,
            expires_secs: expires,
            region: &self.config.region,
            service: "s3",
            credentials: &self.credentials(),
            extra_headers: Vec::new(),
        }))
    }
}

impl ShareDestination for S3Destination {
    fn publish(&self, bundle: &PackedBundle, now: u64) -> Result<Published, ShareError> {
        let endpoint = Endpoint::parse(&self.config.endpoint)?;
        validate_bucket(&self.config.bucket)?;
        let short = &bundle.manifest.signature[..10.min(bundle.manifest.signature.len())];
        let key = object_key(
            &self.config.prefix,
            &format!("{}-{short}", slug(&bundle.manifest.name)),
        );
        let path = endpoint.object_path(&self.config.bucket, &key);
        let encoded_path = crate::sigv4::canonical_uri(&path);
        let timestamp = format_timestamp(now);
        let host = endpoint.host_header();
        let payload_hash = lumen_common::hash::sha256_hex(&bundle.bytes);
        let mut signed_headers = vec![
            ("host".to_owned(), host.clone()),
            ("x-amz-content-sha256".to_owned(), payload_hash.clone()),
            ("x-amz-date".to_owned(), timestamp.clone()),
        ];
        if let Some(token) = self
            .config
            .session_token
            .as_deref()
            .filter(|token| !token.is_empty())
        {
            signed_headers.push(("x-amz-security-token".to_owned(), token.to_owned()));
        }
        let signed = sign_request(&SignRequest {
            method: "PUT",
            path: &path,
            host: &host,
            headers: signed_headers.clone(),
            payload_hash: &payload_hash,
            timestamp: &timestamp,
            region: &self.config.region,
            service: "s3",
            credentials: &self.credentials(),
        });
        let url = format!("{}://{}{}", endpoint.scheme(), host, encoded_path);
        let mut request = http_agent()
            .put(&url)
            .header("x-amz-content-sha256", &payload_hash)
            .header("x-amz-date", &timestamp)
            .header("Authorization", &signed.authorization);
        if let Some(token) = self
            .config
            .session_token
            .as_deref()
            .filter(|token| !token.is_empty())
        {
            request = request.header("x-amz-security-token", token);
        }
        let response = request.send(bundle.bytes.as_slice());
        let (status, body) = finish_http("S3 upload", response)?;
        if !(200..300).contains(&status) {
            return Err(ShareError::Destination(format!(
                "S3 upload returned HTTP {status}: {}",
                error_detail(&body)
            )));
        }
        let public_url = if let Some(base) = self
            .config
            .public_base
            .as_deref()
            .filter(|b| !b.trim().is_empty())
        {
            validate_base_url(base, false)?;
            format!("{}/{}", base.trim_end_matches('/'), key)
        } else {
            let expires = self
                .config
                .expiry_secs
                .unwrap_or(7 * 86_400)
                .clamp(1, 604_800);
            presign_url(&PresignRequest {
                method: "GET",
                scheme: endpoint.scheme(),
                host: &host,
                path: &path,
                timestamp: &timestamp,
                expires_secs: expires,
                region: &self.config.region,
                service: "s3",
                credentials: &self.credentials(),
                extra_headers: Vec::new(),
            })
        };
        Ok(Published {
            id: random_hex(8),
            url: public_url,
            local_path: None,
            remote_id: key,
            token: String::new(),
            expires_at: None,
            destination: DestinationKind::S3,
        })
    }

    fn revoke(&self, link: &SharedLink, now: u64) -> Result<(), ShareError> {
        if link.remote_id.is_empty() {
            return Ok(());
        }
        let endpoint = Endpoint::parse(&self.config.endpoint)?;
        validate_bucket(&self.config.bucket)?;
        let path = endpoint.object_path(&self.config.bucket, &link.remote_id);
        let encoded_path = crate::sigv4::canonical_uri(&path);
        let timestamp = format_timestamp(now);
        let host = endpoint.host_header();
        let empty_hash = lumen_common::hash::sha256_hex(b"");
        let mut signed_headers = vec![
            ("host".to_owned(), host.clone()),
            ("x-amz-content-sha256".to_owned(), empty_hash.clone()),
            ("x-amz-date".to_owned(), timestamp.clone()),
        ];
        if let Some(token) = self
            .config
            .session_token
            .as_deref()
            .filter(|token| !token.is_empty())
        {
            signed_headers.push(("x-amz-security-token".to_owned(), token.to_owned()));
        }
        let signed = sign_request(&SignRequest {
            method: "DELETE",
            path: &path,
            host: &host,
            headers: signed_headers,
            payload_hash: &empty_hash,
            timestamp: &timestamp,
            region: &self.config.region,
            service: "s3",
            credentials: &self.credentials(),
        });
        let url = format!("{}://{}{}", endpoint.scheme(), host, encoded_path);
        let mut request = http_agent()
            .delete(&url)
            .header("x-amz-content-sha256", &empty_hash)
            .header("x-amz-date", &timestamp)
            .header("Authorization", &signed.authorization);
        if let Some(token) = self
            .config
            .session_token
            .as_deref()
            .filter(|token| !token.is_empty())
        {
            request = request.header("x-amz-security-token", token);
        }
        let (status, body) = finish_http("S3 delete", request.call())?;
        if !(200..300).contains(&status) && status != 404 {
            return Err(ShareError::Destination(format!(
                "S3 delete returned HTTP {status}: {}",
                error_detail(&body)
            )));
        }
        Ok(())
    }
}

impl S3Destination {
    fn credentials(&self) -> Credentials {
        Credentials {
            access_key: self.config.access_key.clone(),
            secret_key: self.config.secret_key.clone(),
            session_token: self.config.session_token.clone(),
        }
    }
}

fn object_key(prefix: &str, stem: &str) -> String {
    let clean = stem.trim_matches('/');
    let prefix = prefix.trim_matches('/');
    let name = format!("{clean}.{}", crate::bundle::EXT);
    if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    }
}

fn validate_bucket(bucket: &str) -> Result<(), ShareError> {
    if bucket.is_empty()
        || bucket.len() > 63
        || bucket.starts_with('.')
        || bucket.ends_with('.')
        || !bucket
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.'))
    {
        return Err(ShareError::Config("invalid S3 bucket name".to_owned()));
    }
    Ok(())
}

struct Endpoint {
    scheme: String,
    host: String,
    port: Option<u16>,
    base_path: String,
}

impl Endpoint {
    fn parse(raw: &str) -> Result<Self, ShareError> {
        let (scheme, host, port, target) = lumen_common::web_policy::split_url(raw)
            .map_err(|err| ShareError::Config(format!("invalid endpoint: {err}")))?;
        if target.contains('?') || target.contains('#') {
            return Err(ShareError::Config(
                "endpoint must not contain a query or fragment".to_owned(),
            ));
        }
        if scheme == "http" && !is_loopback_host(&host) {
            return Err(ShareError::Config(
                "S3 endpoint must use https except for loopback test/self-hosted use".to_owned(),
            ));
        }
        let base_path = target.trim_end_matches('/').to_owned();
        Ok(Self {
            scheme,
            host,
            port,
            base_path,
        })
    }

    fn scheme(&self) -> &str {
        &self.scheme
    }

    fn host_header(&self) -> String {
        match self.port {
            Some(port) if !default_port(&self.scheme, port) => format!("{}:{port}", self.host),
            _ => self.host.clone(),
        }
    }

    fn object_path(&self, bucket: &str, key: &str) -> String {
        let base = if self.base_path == "/" || self.base_path.is_empty() {
            String::new()
        } else {
            self.base_path.trim_end_matches('/').to_owned()
        };
        format!("{base}/{bucket}/{key}")
    }
}

fn default_port(scheme: &str, port: u16) -> bool {
    (scheme == "https" && port == 443) || (scheme == "http" && port == 80)
}

fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim_matches(['[', ']']);
    trimmed == "127.0.0.1" || trimmed == "::1"
}

/// Validate a base URL for API calls: HTTPS, or loopback HTTP for local testing and self-hosting.
pub fn validate_base_url(raw: &str, allow_loopback_http: bool) -> Result<String, ShareError> {
    let (scheme, host, port, target) = lumen_common::web_policy::split_url(raw)
        .map_err(|err| ShareError::Config(format!("invalid base URL: {err}")))?;
    if target != "/" {
        return Err(ShareError::Config(
            "base URL must be an origin without a path".to_owned(),
        ));
    }
    if scheme == "http" && !(allow_loopback_http && is_loopback_host(&host)) {
        return Err(ShareError::Config(
            "base URL must use https (http is allowed only on loopback)".to_owned(),
        ));
    }
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    Ok(match port {
        Some(port) if !default_port(&scheme, port) => format!("{scheme}://{host_part}:{port}"),
        _ => format!("{scheme}://{host_part}"),
    })
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(HTTP_TIMEOUT_SECS)))
            .timeout_connect(Some(Duration::from_secs(5)))
            .build(),
    )
}

fn finish_http(
    service: &str,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, Vec<u8>), ShareError> {
    let mut response = response
        .map_err(|err| ShareError::Destination(format!("{service} request failed: {err}")))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(RESPONSE_CAP)
        .read_to_vec()
        .map_err(|err| ShareError::Destination(format!("{service} response failed: {err}")))?;
    Ok((status, body))
}

fn error_detail(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let cleaned: String = text
        .chars()
        .filter(|ch| !ch.is_control())
        .take(200)
        .collect();
    let (redacted, _) = crate::redact::redact_text(&cleaned, None);
    redacted.trim().to_owned()
}

fn run_cli(program: &str, args: &[String]) -> Result<std::process::Output, ShareError> {
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| ShareError::Destination(format!("could not run {program}: {err}")))?;
    let captured = lumen_common::proc::capture(
        &mut child,
        lumen_common::proc::CaptureLimits {
            timeout: Duration::from_secs(CLI_TIMEOUT_SECS),
            max_bytes: 256 * 1024,
            grace: Duration::from_secs(1),
            timeout_grace: Duration::from_millis(200),
        },
    );
    let status = match captured.outcome {
        lumen_common::proc::WaitOutcome::Exited(status) => status,
        lumen_common::proc::WaitOutcome::TimedOut => {
            return Err(ShareError::Destination(format!("{program} timed out")));
        }
        lumen_common::proc::WaitOutcome::Failed(err) => {
            return Err(ShareError::Destination(format!("{program} failed: {err}")));
        }
    };
    Ok(std::process::Output {
        status,
        stdout: captured.stdout,
        stderr: captured.stderr,
    })
}

/// Short human label for a destination.
#[must_use]
pub fn destination_label(kind: DestinationKind) -> &'static str {
    match kind {
        DestinationKind::FileExport => "File export",
        DestinationKind::Companion => "This computer (unlisted link)",
        DestinationKind::GitHubGist => "GitHub secret gist",
        DestinationKind::S3 => "S3-compatible bucket",
    }
}

/// Build a `SharedLink` from a published result and bundle, for storing in `ShareStore`.
#[must_use]
pub fn link_from_published(published: Published, bundle: &PackedBundle, now: u64) -> SharedLink {
    SharedLink {
        id: published.id,
        kind: bundle.manifest.kind,
        name: bundle.manifest.name.clone(),
        destination: published.destination,
        url: published.url,
        local_path: published.local_path,
        remote_id: published.remote_id,
        token: published.token,
        created_at: now,
        expires_at: published.expires_at,
        revoked: false,
        bundle_sha256: bundle.manifest.signature.clone(),
        bundle_bytes: bundle.bytes.len() as u64,
    }
}

/// Publish a bundle with a destination and record it in the store.
pub fn publish_and_record(
    destination: &dyn ShareDestination,
    store: &ShareStore,
    bundle: &PackedBundle,
    now: u64,
) -> Result<SharedLink, ShareError> {
    if bundle.manifest.schema_version == 0 {
        return Err(ShareError::Bundle("schema version is invalid".to_owned()));
    }
    validate_name(&bundle.manifest.name)?;
    // The manifest is verified again on unpack; publishing only packs checked bundles.
    let published = destination.publish(bundle, now)?;
    let link = link_from_published(published, bundle, now);
    store.upsert(link.clone())?;
    Ok(link)
}

/// Whether a bundle kind can use the companion link destination.
#[must_use]
pub fn supports_companion(kind: BundleKind) -> bool {
    matches!(
        kind,
        BundleKind::Session | BundleKind::Artifact | BundleKind::Skills | BundleKind::Workspace
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::{BundleFile, BundleMeta, pack_redacted};
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    struct Request {
        method: String,
        target: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    fn header(request: &Request, name: &str) -> Option<String> {
        request
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    /// One-request-at-a-time local HTTP server for destination tests.
    fn serve(
        expected: usize,
        handler: impl Fn(Request, usize) -> (u16, String) + Send + 'static,
    ) -> (String, Arc<Mutex<Vec<Request>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            for index in 0..expected {
                let (mut stream, _) = listener.accept().expect("accept");
                let request = read_request(&mut stream);
                let response = handler(
                    Request {
                        method: request.0,
                        target: request.1,
                        headers: request.2,
                        body: request.3,
                    },
                    index,
                );
                let (status, body) = response;
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
                seen_clone.lock().expect("lock").push(Request {
                    method: String::new(),
                    target: String::new(),
                    headers: Vec::new(),
                    body: Vec::new(),
                });
            }
        });
        (format!("http://{addr}"), seen, handle)
    }

    fn read_request(
        stream: &mut std::net::TcpStream,
    ) -> (String, String, Vec<(String, String)>, Vec<u8>) {
        use std::io::Read;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut chunk).expect("read");
            assert!(n > 0, "connection closed before headers");
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
        let mut lines = head.split("\r\n");
        let first = lines.next().unwrap_or_default();
        let mut parts = first.split_whitespace();
        let method = parts.next().unwrap_or_default().to_owned();
        let target = parts.next().unwrap_or_default().to_owned();
        let mut headers = Vec::new();
        let mut content_length = 0usize;
        for line in lines {
            if line.is_empty() {
                continue;
            }
            if let Some((key, value)) = line.split_once(':') {
                let key = key.trim().to_owned();
                let value = value.trim().to_owned();
                if key.eq_ignore_ascii_case("content-length") {
                    content_length = value.parse().unwrap_or(0);
                }
                headers.push((key, value));
            }
        }
        let mut body = buf[header_end..].to_vec();
        while body.len() < content_length {
            let n = stream.read(&mut chunk).expect("read body");
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(content_length);
        (method, target, headers, body)
    }

    fn bundle() -> PackedBundle {
        let meta = BundleMeta {
            name: "Alpha".to_owned(),
            description: "tools".to_owned(),
            creator: "lumen".to_owned(),
            created_at: 1_700_000_000,
        };
        pack_redacted(
            BundleKind::Skills,
            &meta,
            vec![BundleFile::new(
                "skills/alpha/SKILL.md",
                b"# Alpha\n".to_vec(),
            )],
            None,
        )
        .expect("pack")
        .0
    }

    fn temp_dir(label: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-share", label)
    }

    #[test]
    fn file_export_writes_private_bundle_and_revokes() {
        let dir = temp_dir("file-export");
        let dest = FileExport::new(dir.join("out"));
        let bundle = bundle();
        let store = ShareStore::new(&*dir);
        let link = publish_and_record(&dest, &store, &bundle, 10).expect("publish");
        let path = link.local_path.clone().expect("local path");
        assert!(Path::new(&path).is_file());
        let bytes = fs::read(&path).expect("read");
        assert_eq!(bytes, bundle.bytes);
        assert_eq!(store.load().expect("load").len(), 1);
        dest.revoke(&link, 11).expect("revoke");
        assert!(!Path::new(&path).exists());
    }

    #[test]
    fn companion_link_is_expiring_and_tokenised() {
        let dir = temp_dir("companion-dest");
        let store = ShareStore::new(&*dir);
        let dest = CompanionDestination {
            store: store.clone(),
            base_url: "http://127.0.0.1:7341".to_owned(),
            ttl_secs: 60,
        };
        let bundle = bundle();
        let link = publish_and_record(&dest, &store, &bundle, 100).expect("publish");
        assert!(link.url.starts_with("http://127.0.0.1:7341/s/"));
        assert_eq!(link.expires_at, Some(160));
        assert!(link.token.len() >= 32);
        let (read, bytes) = store
            .read_companion_bundle(&link.id, &link.token, 120)
            .expect("read")
            .expect("present");
        assert_eq!(read.id, link.id);
        assert_eq!(bytes, bundle.bytes);
        assert!(
            store
                .read_companion_bundle(&link.id, &link.token, 160)
                .expect("read")
                .is_none()
        );
        store.revoke(&link.id).expect("revoke");
        assert!(
            store
                .read_companion_bundle(&link.id, &link.token, 120)
                .expect("read")
                .is_none()
        );
    }

    #[test]
    fn gist_rest_publish_and_revoke_against_fake_server() {
        let (base, seen, handle) = serve(2, |request, index| {
            if index == 0 {
                assert_eq!(request.method, "POST");
                assert_eq!(request.target, "/gists");
                assert_eq!(
                    header(&request, "authorization").as_deref(),
                    Some("Bearer gist-token")
                );
                let value: Value = serde_json::from_slice(&request.body).expect("json");
                assert_eq!(value.get("public").and_then(Value::as_bool), Some(false));
                let files = value
                    .get("files")
                    .and_then(Value::as_object)
                    .expect("files");
                let file = files.values().next().expect("file");
                let content = file
                    .get("content")
                    .and_then(Value::as_str)
                    .expect("content");
                let decoded = crate::util::base64_decode(content).expect("base64");
                assert!(decoded.starts_with(&[0x1f, 0x8b]), "gzip magic");
                (
                    201,
                    r#"{"id":"g1","html_url":"https://gist.github.com/g1"}"#.to_owned(),
                )
            } else {
                assert_eq!(request.method, "DELETE");
                assert_eq!(request.target, "/gists/g1");
                (204, String::new())
            }
        });
        let dest = GistDestination {
            config: GistConfig {
                token: Some("gist-token".to_owned()),
                base_url: base,
                gh_program: None,
            },
        };
        let dir = temp_dir("gist");
        let store = ShareStore::new(&*dir);
        let link = publish_and_record(&dest, &store, &bundle(), 10).expect("publish");
        assert_eq!(link.url, "https://gist.github.com/g1");
        assert_eq!(link.remote_id, "g1");
        dest.revoke(&link, 11).expect("revoke");
        handle.join().expect("server thread");
        assert_eq!(seen.lock().expect("seen").len(), 2);
    }

    #[test]
    fn s3_put_is_signed_and_returns_presigned_get() {
        let (base, _seen, handle) = serve(2, |request, index| {
            if index == 0 {
                assert_eq!(request.method, "PUT");
                assert!(request.target.starts_with("/bucket/skills/"));
                assert!(request.target.ends_with(".lumenshare"));
                let auth = header(&request, "authorization").expect("authorization");
                assert!(
                    auth.starts_with("AWS4-HMAC-SHA256 Credential=AKID"),
                    "{auth}"
                );
                let timestamp = header(&request, "x-amz-date").expect("date");
                let payload_hash = header(&request, "x-amz-content-sha256").expect("payload hash");
                assert_eq!(payload_hash, lumen_common::hash::sha256_hex(&request.body));
                let host = header(&request, "host").expect("host");
                let expected = sign_request(&SignRequest {
                    method: "PUT",
                    path: &request.target,
                    host: &host,
                    headers: vec![
                        ("host".into(), host.clone()),
                        ("x-amz-content-sha256".into(), payload_hash.clone()),
                        ("x-amz-date".into(), timestamp.clone()),
                    ],
                    payload_hash: &payload_hash,
                    timestamp: &timestamp,
                    region: "us-east-1",
                    service: "s3",
                    credentials: &Credentials {
                        access_key: "AKID".into(),
                        secret_key: "secret".into(),
                        session_token: None,
                    },
                });
                assert_eq!(auth, expected.authorization);
                (200, String::new())
            } else {
                assert_eq!(request.method, "DELETE");
                assert!(request.target.starts_with("/bucket/skills/"));
                (204, String::new())
            }
        });
        let dest = S3Destination {
            config: S3Config {
                endpoint: base.clone(),
                bucket: "bucket".into(),
                region: "us-east-1".into(),
                access_key: "AKID".into(),
                secret_key: "secret".into(),
                session_token: None,
                prefix: "skills".into(),
                public_base: None,
                expiry_secs: Some(3600),
            },
        };
        let dir = temp_dir("s3");
        let store = ShareStore::new(&*dir);
        let link = publish_and_record(&dest, &store, &bundle(), 1_700_000_000).expect("publish");
        assert!(link.url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(link.url.contains("X-Amz-Expires=3600"));
        assert!(link.url.contains("X-Amz-Signature="));
        assert!(link.remote_id.starts_with("skills/"));
        dest.revoke(&link, 1_700_000_100).expect("revoke");
        handle.join().expect("server thread");
    }

    #[test]
    fn s3_presigned_put_url_contains_put_signature() {
        let dest = S3Destination {
            config: S3Config {
                endpoint: "https://s3.us-east-1.amazonaws.com".into(),
                bucket: "bucket".into(),
                region: "us-east-1".into(),
                access_key: "AKID".into(),
                secret_key: "secret".into(),
                session_token: None,
                prefix: "shares".into(),
                public_base: None,
                expiry_secs: None,
            },
        };
        let url = dest
            .presign_put("shares/a.lumenshare", 1_700_000_000)
            .expect("presign");
        assert!(url.starts_with("https://s3.us-east-1.amazonaws.com/bucket/shares/a.lumenshare?"));
        assert!(url.contains("X-Amz-Signature="));
        assert!(url.contains("X-Amz-Expires=604800"));
    }

    #[test]
    fn base_url_policy_rejects_insecure_remote_and_credentials() {
        assert!(validate_base_url("http://api.github.com", true).is_err());
        assert!(validate_base_url("https://user:pass@api.github.com", true).is_err());
        assert!(validate_base_url("http://127.0.0.1:9999", true).is_ok());
        assert!(validate_base_url("https://api.github.com/extra", true).is_err());
        assert!(validate_base_url("https://api.github.com", false).is_ok());
    }
}
