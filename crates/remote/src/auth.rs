//! Credential checks for the SSH handler.

use std::sync::Arc;

use russh::keys::PublicKey;

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |diff, (l, r)| diff | (l ^ r)) == 0
}

#[derive(Clone)]
pub(crate) struct AuthData {
    authorized: Arc<Vec<PublicKey>>,
    password: Option<Arc<str>>,
}

impl AuthData {
    /// An empty password is "no password": it must never let a blank login through.
    pub(crate) fn new(authorized: Vec<PublicKey>, password: Option<String>) -> Self {
        Self {
            authorized: Arc::new(authorized),
            password: password.filter(|p| !p.is_empty()).map(Arc::from),
        }
    }

    pub(crate) fn has_credentials(&self) -> bool {
        !self.authorized.is_empty() || self.password.is_some()
    }

    pub(crate) fn check_password(&self, candidate: &str) -> bool {
        self.password
            .as_deref()
            .is_some_and(|expected| constant_time_eq(candidate.as_bytes(), expected.as_bytes()))
    }

    pub(crate) fn check_public_key(&self, key: &PublicKey) -> bool {
        self.authorized
            .iter()
            .any(|allowed| allowed.key_data() == key.key_data())
    }
}
