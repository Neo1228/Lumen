//! Local-first sharing for Lumen: redacted `.lumenshare` bundles, SigV4 object-store uploads,
//! GitHub secret gists, expiring companion links, file export, and trusted skill import.
//!
//! There is no Lumen-operated sharing service. Every destination runs on this computer, the
//! companion server the user already owns, a GitHub account the user authenticates, or a bucket
//! the user supplies. See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]

pub mod bundle;
pub mod destinations;
mod error;
pub mod redact;
pub mod sigv4;
pub mod skills;
pub mod store;
pub mod util;

pub use bundle::{
    BundleFile, BundleKind, BundleMeta, Manifest, PackedBundle, UnpackedBundle, artifact_bundle,
    pack, pack_redacted, session_bundle, skills_bundle, unpack, workspace_bundle,
};
pub use destinations::{
    CompanionDestination, FileExport, GistDestination, Published, S3Destination, ShareDestination,
    destination_from_settings, destination_label, link_from_published, publish_and_record,
};
pub use error::ShareError;
pub use redact::{RedactionReport, redact_bytes, redact_text};
pub use sigv4::{
    Credentials, PresignRequest, SignRequest, SignedHeaders, format_timestamp, presign_url,
    sign_request,
};
pub use skills::{
    Freshness, GitBackend, HttpFetcher, ImportPreview, ImportSource, PublishPreview, SkillFolder,
    SystemGit, TrustDecision, import_bundle, import_from, install_preview, prepare_skills_bundle,
    publish_skills, publish_skills_to_git, read_skill_folder,
};
pub use store::{
    DestinationKind, GistConfig, ProvenanceStore, S3Config, ShareSettings, ShareStore, SharedLink,
    SkillProvenance,
};
