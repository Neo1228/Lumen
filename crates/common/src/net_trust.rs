//! `SSL_CERT_FILE` and `SSL_CERT_DIR` on Linux and BSD: when set, they replace the system's
//! certificate store, as they do for other tools there. macOS and Windows ignore them.
//!
//! The variables are read through [`crate::proc::login_env`], so a desktop start sees what a
//! terminal start sees. They are never honoured silently: [`CertOverride::sources`] is shown in
//! Settings, by `lumen doctor` and in the start-up log.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::proc::login_env;

pub const FILE_VAR: &str = "SSL_CERT_FILE";
pub const DIR_VAR: &str = "SSL_CERT_DIR";

/// The certificate locations that replace the system's store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertOverride {
    pub file: Option<PathBuf>,
    pub dirs: Vec<PathBuf>,
}

/// What is in force on this computer.
#[must_use]
pub fn cert_override() -> Option<CertOverride> {
    let honoured = cfg!(all(unix, not(target_os = "macos")));
    honoured
        .then(|| override_from(|name| login_env::var_os(name)))
        .flatten()
}

/// The same selection rustls-native-certs makes from the process environment.
#[must_use]
pub fn override_from(lookup: impl Fn(&str) -> Option<OsString>) -> Option<CertOverride> {
    let file = lookup(FILE_VAR).map(PathBuf::from);
    let dirs: Vec<PathBuf> = lookup(DIR_VAR)
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|dir| !dir.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default();
    (file.is_some() || !dirs.is_empty()).then_some(CertOverride { file, dirs })
}

impl CertOverride {
    /// `SSL_CERT_FILE=/path`, each variable in force with its value.
    #[must_use]
    pub fn sources(&self) -> String {
        let file = self
            .file
            .as_ref()
            .map(|file| format!("{FILE_VAR}={}", file.display()));
        let dirs = (!self.dirs.is_empty()).then(|| {
            let joined = std::env::join_paths(&self.dirs).unwrap_or_default();
            format!("{DIR_VAR}={}", joined.display())
        });
        let all = file.into_iter().chain(dirs).collect::<Vec<_>>().join(", ");
        crate::visible::reveal(&all).into_owned()
    }

    /// The line that says so, for logs and `lumen doctor`.
    #[must_use]
    pub fn notice(&self) -> String {
        format!("{} replaces the system's certificate store", self.sources())
    }

    /// The certificates found there. An unreadable location yields none, so every certificate
    /// is refused rather than judged by a store the user replaced.
    #[must_use]
    pub fn load(&self) -> Vec<Vec<u8>> {
        let file = rustls_native_certs::load_certs_from_paths(self.file.as_deref(), None).certs;
        let dirs = self
            .dirs
            .iter()
            .flat_map(|dir| rustls_native_certs::load_certs_from_paths(None, Some(dir)).certs);
        file.into_iter()
            .chain(dirs)
            .map(|cert| cert.as_ref().to_vec())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        |name| {
            pairs
                .iter()
                .find(|(known, _)| *known == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn either_variable_is_in_force_and_named() {
        assert_eq!(override_from(env(&[])), None);
        assert_eq!(override_from(env(&[(DIR_VAR, "")])), None);
        let both = override_from(env(&[(FILE_VAR, "/x/ca.pem"), (DIR_VAR, "/x/certs")]));
        assert_eq!(
            both.as_ref().map(CertOverride::sources).as_deref(),
            Some("SSL_CERT_FILE=/x/ca.pem, SSL_CERT_DIR=/x/certs")
        );
    }

    #[test]
    fn the_listed_file_is_read_and_a_missing_one_yields_no_root() -> Result<(), String> {
        let dir = crate::testutil::temp_dir("trust-override");
        let path = dir.join("roots.pem");
        let key = rcgen::KeyPair::generate().map_err(|err| err.to_string())?;
        let cert = rcgen::CertificateParams::new(vec!["root.test".to_owned()])
            .and_then(|params| params.self_signed(&key))
            .map_err(|err| err.to_string())?;
        std::fs::write(&path, cert.pem()).map_err(|err| err.to_string())?;
        let found = CertOverride {
            file: Some(path),
            dirs: Vec::new(),
        };
        assert_eq!(found.load(), vec![cert.der().to_vec()]);
        let missing = CertOverride {
            file: Some(dir.join("absent.pem")),
            dirs: Vec::new(),
        };
        assert!(missing.load().is_empty());
        Ok(())
    }
}
